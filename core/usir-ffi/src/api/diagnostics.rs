// SPDX-License-Identifier: AGPL-3.0-only

//! [`DiagnosticsApi`]: what the measuring pages of test builds measure on
//! real phones. No result holds an address, an account or the content of a
//! message.
//!
//! Every measurement is a [`MeasurementTask`], and only one runs at a time:
//! starting another fails with `USIR_DIAGNOSTICS_BUSY` (`Conflict`). The app
//! writes the results down as the JSON lines of
//! `tests/e2e/wp1/mainland_probe.py`, which sums them up.
//!
//! WP9 defines the first two, the way to a server and the archive. The times
//! of direct connections come from WP5, the arrival of pushes from WP9.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flutter_rust_bridge::frb;
use usir_measure::connection::Server;
use usir_types::{SecretStore, UsirError};

use crate::api::task::{TaskHandle, TaskProgress};
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::measure::{MadeUp, Results};

/// The error codes of this module.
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
    /// The step, a fixed name such as `tls` or `archive_open`.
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
        Ok(self.core.measurements.state(&self.made_up()?))
    }

    /// Fills an archive with `messages` made-up messages and takes in some
    /// more one by one, the first half of measuring an archive. A million need
    /// 1.4 GB and some minutes. The archive is not the user's: it has its own
    /// directory and key, and the user's stays closed. It ends with
    /// `USIR_ARCHIVE_STORAGE_FULL` when the phone has too little space. After an
    /// error or a cancel nothing is left.
    pub async fn fill_archive(&self, messages: u32) -> Result<MeasurementTask, UsirError> {
        self.core.measurements.fill(self.made_up()?, messages)
    }

    /// The second half: opens the archive as an app that has just started, and
    /// does what a user does. Nothing is left of the archive afterwards, also
    /// after an error or a cancel. Fails with `USIR_DIAGNOSTICS_RESTART_NEEDED`
    /// (`Conflict`) when the archive was filled since the app started, and with
    /// `USIR_CLIENT_NOT_FOUND` when there is none.
    pub async fn measure_archive(&self) -> Result<MeasurementTask, UsirError> {
        self.core.measurements.look(self.made_up()?)
    }

    /// Deletes the archive of [`Self::fill_archive`] without measuring it.
    pub async fn discard_archive(&self) -> Result<(), UsirError> {
        self.core.measurements.discard(&self.made_up()?).await
    }

    fn made_up(&self) -> Result<MadeUp, UsirError> {
        Ok(MadeUp::new(Path::new(&self.core.host.data_dir), secret_store()?))
    }
}

/// The phone's own. A computer has none yet.
fn secret_store() -> Result<Arc<dyn SecretStore>, UsirError> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return Ok(usir_platform::secret_store());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    Err(UsirError::unsupported("this device has no secret store"))
}
