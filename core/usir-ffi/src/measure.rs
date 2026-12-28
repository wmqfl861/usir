// SPDX-License-Identifier: AGPL-3.0-only

//! What is behind [`crate::api::diagnostics`]: the tasks that run the
//! measurements of `usir-measure`, one at a time, and the archive that one of
//! them is about. Not part of the bindings.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use std::{fs, io};

use futures::future::{BoxFuture, Either, select};
use usir_core::online::Modules;
use usir_core::{OsRng, SystemClock};
use usir_measure::connection::Server;
use usir_measure::direct::{Network, Side};
use usir_measure::{archive, connection, direct};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_types::{Archive, ErrorKind, Result, SecretStore, UserId, UsirError};

use crate::api::diagnostics::{ArchiveMeasurement, Measurement, MeasurementTask, codes};
use crate::api::task::{TaskHandle, TaskProgress};
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::task::{TaskReporter, cancelled_error};

/// The measurements of one core library.
#[derive(Default)]
pub(crate) struct Measurements {
    running: Arc<tokio::sync::Mutex<()>>,
    /// The archive if it was made since the app started. It stays open until
    /// it is deleted: the system stops an app before the app closes anything.
    filled: Filled,
}

type Filled = Arc<Mutex<Option<Arc<dyn Archive>>>>;

impl Measurements {
    /// `rounds` rounds of [`connection`], one every `gap`.
    pub(crate) fn connection(&self, server: Server, rounds: u32, gap: Duration) -> Result<MeasurementTask> {
        self.start(move |report| {
            Box::pin(async move {
                let mut record = report.rounds(rounds);
                report
                    .unless_cancelled(async {
                        connection::rounds(&server, rounds, gap, &SystemClock, &OsRng, &mut record).await;
                        Ok(())
                    })
                    .await
            })
        })
    }

    /// Waits for other phones until it is cancelled ([`direct::answer`]).
    pub(crate) fn answer(&self, core: Arc<Core>, network: Network) -> Result<MeasurementTask> {
        self.start(move |report| {
            Box::pin(async move {
                let (core, channels) = (&*core, &AtomicU32::new(0));
                let wait = core.online.with(|modules| async move {
                    let came_up = || {
                        let channels = channels.fetch_add(1, Ordering::Relaxed) + 1;
                        report.progress(channels, None, "p2p");
                    };
                    direct::answer(side(&modules, core), &network, &came_up).await;
                    Err(UsirError::closed("the account has logged out"))
                });
                report.unless_cancelled(wait).await
            })
        })
    }

    /// `rounds` rounds of [`direct`] with the phone of `user`.
    pub(crate) fn direct(&self, core: Arc<Core>, user: UserId, rounds: u32) -> Result<MeasurementTask> {
        self.start(move |report| {
            Box::pin(async move {
                let core = &*core;
                let measure = core.online.with(|modules| async move {
                    let mut record = report.rounds(rounds);
                    direct::rounds(side(&modules, core), &user, rounds, &mut record).await
                });
                report.unless_cancelled(measure).await
            })
        })
    }

    /// The first half of [`archive`]. Leaves nothing when it fails or is
    /// cancelled.
    pub(crate) fn fill(&self, archive: MadeUp, messages: u32) -> Result<MeasurementTask> {
        let filled = self.filled.clone();
        self.start(move |report| {
            Box::pin(async move {
                close(&filled);
                match report.unless_cancelled(archive.fill(messages, report)).await {
                    Ok(open) => {
                        *lock(&filled) = Some(open);
                        Ok(())
                    }
                    Err(error) => {
                        archive.discard().await?;
                        Err(error)
                    }
                }
            })
        })
    }

    /// The second half of [`archive`]. Leaves nothing in any case.
    pub(crate) fn look(&self, archive: MadeUp) -> Result<MeasurementTask> {
        match self.state(&archive) {
            ArchiveMeasurement::None => return Err(UsirError::not_found("there is no archive to measure")),
            ArchiveMeasurement::RestartNeeded => {
                let message = "the archive was made since the app started";
                return Err(UsirError::new(ErrorKind::Conflict, codes::RESTART_NEEDED, message));
            }
            ArchiveMeasurement::Ready => {}
        }
        self.start(move |report| {
            Box::pin(async move {
                let outcome = report.unless_cancelled(archive.look(report)).await;
                archive.discard().await?;
                outcome
            })
        })
    }

    pub(crate) fn state(&self, archive: &MadeUp) -> ArchiveMeasurement {
        if !archive.dir.join(COMPLETE).exists() {
            ArchiveMeasurement::None
        } else if lock(&self.filled).is_some() {
            ArchiveMeasurement::RestartNeeded
        } else {
            ArchiveMeasurement::Ready
        }
    }

    pub(crate) async fn discard(&self, archive: &MadeUp) -> Result<()> {
        let _running = self.running.try_lock().map_err(|_| busy())?;
        close(&self.filled);
        archive.discard().await
    }

    /// Runs `action`, unless a task or another one is running.
    pub(crate) async fn alone<T>(&self, action: impl Future<Output = Result<T>>) -> Result<T> {
        let _running = self.running.try_lock().map_err(|_| busy())?;
        action.await
    }

    /// Runs `action` as a task, unless another one is running. Needs a tokio
    /// runtime.
    fn start(
        &self,
        action: impl for<'a> FnOnce(&'a Report) -> BoxFuture<'a, Result<()>> + Send + 'static,
    ) -> Result<MeasurementTask> {
        let running = self.running.clone().try_lock_owned().map_err(|_| busy())?;
        let (task, reporter) = TaskHandle::start();
        let results = Arc::<Results>::default();
        let report = Report {
            reporter,
            results: results.clone(),
        };
        tokio::spawn(async move {
            let outcome = action(&report).await;
            drop(running);
            report.results.end();
            report.reporter.finish(outcome);
        });
        Ok(MeasurementTask::new(task, results))
    }
}

/// Asks the phone of `user` for its network ([`direct::meet`]).
pub(crate) async fn meet(core: &Core, user: UserId) -> Result<Network> {
    let meet = |modules| async move { direct::meet(side(&modules, core), &user).await };
    core.online.with(meet).await
}

/// This phone, as its direct chats connect.
fn side<'a>(modules: &'a Modules, core: &'a Core) -> Side<'a> {
    Side {
        matrix: &*modules.login.device.matrix,
        signaling: &*modules.signaling,
        connector: &*modules.connector,
        clock: &*core.clock,
    }
}

fn lock(filled: &Filled) -> MutexGuard<'_, Option<Arc<dyn Archive>>> {
    filled.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Closes the archive. The space of its files is free only once they are
/// deleted and nothing has them open any more.
fn close(filled: &Filled) {
    let open = lock(filled).take();
    drop(open);
}

fn busy() -> UsirError {
    UsirError::new(ErrorKind::Conflict, codes::BUSY, "another measurement is running")
}

// -- reporting --------------------------------------------------------------------

/// Where a task reports.
struct Report {
    reporter: TaskReporter,
    results: Arc<Results>,
}

impl Report {
    fn progress(&self, done: u32, total: Option<u32>, stage: &str) {
        self.reporter.progress(TaskProgress {
            done: done.into(),
            total: total.map(Into::into),
            stage: stage.to_owned(),
        });
    }

    fn result(&self, round: u32, result: usir_measure::Measurement) {
        self.results.add(Measurement::of(round, result));
    }

    /// Takes the results of this many rounds.
    fn rounds(&self, rounds: u32) -> impl FnMut(u32, usir_measure::Measurement) + Send {
        move |round, result| {
            self.progress(round - 1, Some(rounds), result.step);
            self.result(round, result);
        }
    }

    /// `action`, which stops where it is when the app cancels the task.
    async fn unless_cancelled<T>(&self, action: impl Future<Output = Result<T>>) -> Result<T> {
        // Not `pin!`: the generator of the bindings cannot read what it expands
        // to.
        match select(Box::pin(action), Box::pin(self.reporter.cancelled())).await {
            Either::Left((outcome, _)) => outcome,
            Either::Right(_) => Err(cancelled_error()),
        }
    }
}

/// The results of a task: those so far, and who listens for more.
#[derive(Default)]
pub(crate) struct Results(Mutex<Listeners>);

#[derive(Default)]
struct Listeners {
    so_far: Vec<Measurement>,
    sinks: Vec<StreamSink<Measurement>>,
    ended: bool,
}

impl Results {
    fn lock(&self) -> MutexGuard<'_, Listeners> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Every result so far, then each new one until the end.
    pub(crate) fn subscribe(&self, sink: StreamSink<Measurement>) {
        let mut listeners = self.lock();
        for result in &listeners.so_far {
            if sink.add(result.clone()).is_err() {
                return;
            }
        }
        if !listeners.ended {
            listeners.sinks.push(sink);
        }
    }

    fn add(&self, result: Measurement) {
        let mut listeners = self.lock();
        listeners.sinks.retain(|sink| sink.add(result.clone()).is_ok());
        listeners.so_far.push(result);
    }

    /// Dropping the sinks closes the streams.
    fn end(&self) {
        let mut listeners = self.lock();
        listeners.ended = true;
        listeners.sinks.clear();
    }

    #[cfg(test)]
    pub(crate) fn so_far(&self) -> Vec<Measurement> {
        self.lock().so_far.clone()
    }
}

// -- the archive ------------------------------------------------------------------

/// The directory of the made-up archive in the app's data directory, and the
/// name of its key in the phone's secret store.
const NAME: &str = "measurement";
/// A file in the directory once the archive is complete.
const COMPLETE: &str = "complete";

/// The archive that is measured. It has a directory and a key of its own;
/// nothing here touches the user's.
#[derive(Clone)]
pub(crate) struct MadeUp {
    dir: PathBuf,
    secrets: Arc<dyn SecretStore>,
}

impl MadeUp {
    pub(crate) fn new(data_dir: &Path, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            dir: data_dir.join(NAME),
            secrets,
        }
    }

    async fn open(&self) -> Result<Arc<dyn Archive>> {
        let config = ArchiveConfig {
            dir: self.dir.clone(),
            key_name: NAME.to_owned(),
        };
        Ok(Arc::new(
            SqlArchive::open(&config, &*self.secrets, Arc::new(OsRng)).await?,
        ))
    }

    /// Makes the archive, which stays open.
    async fn fill(&self, messages: u32, report: &Report) -> Result<Arc<dyn Archive>> {
        // What an earlier attempt left, if the system stopped the app.
        self.discard().await?;
        fs::create_dir_all(&self.dir).map_err(|error| file_error("make the directory", &error))?;
        archive::check_space(&self.dir, messages as usize)?;
        let archive = self.open().await?;
        let record = &mut |result| report.result(1, result);
        let written = &mut |count: usize| report.progress(count as u32, Some(messages), "fill");
        archive::fill(&*archive, messages as usize, &SystemClock, record, written).await?;
        fs::write(self.dir.join(COMPLETE), []).map_err(|error| file_error("mark the archive", &error))?;
        Ok(archive)
    }

    async fn look(&self, report: &Report) -> Result<()> {
        let mut done = 0;
        let record = &mut |result: usir_measure::Measurement| {
            done += 1;
            report.progress(done, None, result.step);
            report.result(1, result);
        };
        archive::look(self.open(), &SystemClock, record).await
    }

    /// Deletes the archive and its key.
    async fn discard(&self) -> Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(file_error("delete the archive", &error));
            }
            _ => {}
        }
        self.secrets.delete(NAME).await
    }
}

fn file_error(what: &str, error: &io::Error) -> UsirError {
    UsirError::internal(format!("measuring: {what}: {}", error.kind()))
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use usir_testkit::platform::MemorySecretStore;
    use usir_types::SecretBytes;
    use usir_types::archive::codes::STORAGE_FULL;

    use super::*;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Runtime::new().unwrap()
    }

    fn steps(task: &MeasurementTask) -> Vec<String> {
        let results = task.results_so_far();
        assert!(results.iter().all(|result| result.error.is_none()));
        results.into_iter().map(|result| result.step).collect()
    }

    #[test]
    fn an_archive_is_measured_in_the_next_start_and_leaves_nothing() {
        let runtime = runtime();
        let _runtime = runtime.enter();
        let data = tempfile::tempdir().unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        block_on(secrets.put("archive", SecretBytes::new(vec![1]))).unwrap();
        fs::create_dir(data.path().join("archive")).unwrap();
        let archive = MadeUp::new(data.path(), secrets.clone());

        let app = Measurements::default();
        assert_eq!(app.state(&archive), ArchiveMeasurement::None);
        assert_eq!(app.look(archive.clone()).err().unwrap().kind, ErrorKind::NotFound);
        // The system stopped the app while it made an archive.
        fs::create_dir(&archive.dir).unwrap();
        fs::write(archive.dir.join("archive.db"), "half of it").unwrap();
        assert_eq!(app.state(&archive), ArchiveMeasurement::None);

        let task = app.fill(archive.clone(), 1000).unwrap();
        assert_eq!(app.look(archive.clone()).err().unwrap().kind, ErrorKind::NotFound);
        assert_eq!(block_on(app.discard(&archive)).unwrap_err().code, codes::BUSY);
        block_on(task.wait()).unwrap();
        assert_eq!(steps(&task)[..2], ["archive_fill", "archive_fill_slowest"]);
        assert_eq!(app.state(&archive), ArchiveMeasurement::RestartNeeded);
        assert_eq!(app.look(archive.clone()).err().unwrap().code, codes::RESTART_NEEDED);

        // The app ends, and starts again.
        drop(app);
        let app = Measurements::default();
        assert_eq!(app.state(&archive), ArchiveMeasurement::Ready);
        let task = app.look(archive.clone()).unwrap();
        block_on(task.wait()).unwrap();
        assert_eq!(steps(&task)[..2], ["archive_open", "archive_list"]);

        assert_eq!(app.state(&archive), ArchiveMeasurement::None);
        assert!(!archive.dir.exists());
        assert!(data.path().join("archive").exists());
        assert_eq!(secrets.names(), ["archive"]);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_deleted_archive_takes_no_space() {
        let runtime = runtime();
        let _runtime = runtime.enter();
        let data = tempfile::tempdir().unwrap();
        let archive = MadeUp::new(data.path(), Arc::new(MemorySecretStore::new()));
        let app = Measurements::default();
        let task = app.fill(archive.clone(), 1000).unwrap();
        block_on(task.wait()).unwrap();
        let open_files = || {
            let open = fs::read_dir("/proc/self/fd").unwrap();
            let names = open.filter_map(|file| fs::read_link(file.unwrap().path()).ok());
            names.filter(|name| name.starts_with(&archive.dir)).count()
        };
        assert_ne!(open_files(), 0);
        block_on(app.discard(&archive)).unwrap();
        assert_eq!(open_files(), 0);
        assert_eq!(app.state(&archive), ArchiveMeasurement::None);
    }

    #[test]
    fn a_cancelled_task_leaves_no_archive() {
        let runtime = runtime();
        let _runtime = runtime.enter();
        let data = tempfile::tempdir().unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        let archive = MadeUp::new(data.path(), secrets.clone());
        let app = Measurements::default();
        let task = app.fill(archive.clone(), 1_000_000).unwrap();
        block_on(task.cancel()).unwrap();
        assert_eq!(block_on(task.wait()).unwrap_err().kind, ErrorKind::Cancelled);
        assert!(!archive.dir.exists());
        assert!(secrets.names().is_empty());
        // Another one can start.
        block_on(app.discard(&archive)).unwrap();
    }

    #[test]
    fn a_full_phone_is_not_measured() {
        let runtime = runtime();
        let _runtime = runtime.enter();
        let data = tempfile::tempdir().unwrap();
        let archive = MadeUp::new(data.path(), Arc::new(MemorySecretStore::new()));
        // Some five terabytes.
        let task = Measurements::default().fill(archive.clone(), u32::MAX).unwrap();
        assert_eq!(block_on(task.wait()).unwrap_err().code, STORAGE_FULL);
        assert!(!archive.dir.exists());
    }

    #[test]
    fn a_connection_is_measured_round_by_round() {
        let runtime = runtime();
        let _runtime = runtime.enter();
        let server = Server::new("https://nowhere.invalid").unwrap();
        let task = Measurements::default().connection(server, 2, Duration::ZERO).unwrap();
        block_on(task.wait()).unwrap();
        let results = task.results_so_far();
        // The computer's name server may take too long to say that there is no such name.
        let went_nowhere = |result: &Measurement| matches!(result.error.as_deref(), Some("dns" | "timeout"));
        assert!(results.iter().all(went_nowhere));
        let rounds: Vec<u32> = results.iter().map(|result| result.round).collect();
        assert_eq!(rounds, [1, 1, 1, 1, 2, 2, 2, 2]);
    }
}
