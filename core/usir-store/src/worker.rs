// SPDX-License-Identifier: AGPL-3.0-only

//! Threads that wait for the disk, most of them with an SQLite connection of
//! their own. Whatever blocks never runs on the caller's executor.

use std::convert::Infallible;
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::Shared;
use usir_types::archive::codes;
use usir_types::{Result, UsirError};

/// Answers whether what the thread works with is spent.
type Job<C> = Box<dyn FnOnce(&mut C) -> bool + Send>;

/// Whether a job with this answer has spent its connection: one damaged page
/// in the file, and SQLCipher refuses every page on it from then on.
fn is_spent<T>(answer: &Result<T>) -> bool {
    answer.as_ref().is_err_and(|e| e.code == codes::UNREADABLE)
}

/// Raised once something of an archive could not be read because of damage.
#[derive(Clone)]
pub(crate) struct Alarm {
    raise: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    raised: Shared<oneshot::Receiver<()>>,
}

impl Alarm {
    pub(crate) fn new() -> Self {
        let (raise, raised) = oneshot::channel();
        Self {
            raise: Arc::new(Mutex::new(Some(raise))),
            raised: raised.shared(),
        }
    }

    fn raise(&self) {
        if let Some(raise) = self.raise.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = raise.send(());
        }
    }

    /// Completes when it is raised, with `true`, or when nobody is left who
    /// could.
    pub(crate) fn raised(&self) -> impl Future<Output = bool> + Send + use<> {
        self.raised.clone().map(|raised| raised.is_ok())
    }
}

/// Threads that take jobs from one queue, each with a connection of its own,
/// or whatever else `C` is.
pub(crate) struct Workers<C> {
    handle: Handle<C>,
    /// None once they have ended.
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// Hands jobs to the threads of some [`Workers`]. It does not keep them there:
/// once those are gone, every job fails.
pub(crate) struct Handle<C> {
    /// `None` when the threads take no more.
    jobs: Arc<Mutex<Option<Sender<Job<C>>>>>,
}

impl<C> Clone for Handle<C> {
    fn clone(&self) -> Self {
        Self {
            jobs: Arc::clone(&self.jobs),
        }
    }
}

impl<C> Deref for Workers<C> {
    type Target = Handle<C>;

    fn deref(&self) -> &Handle<C> {
        &self.handle
    }
}

impl<C: 'static> Workers<C> {
    /// Starts `count` threads. Each opens its connection with `open`; fails if
    /// one of them cannot. They raise the `alarm` for whatever damage they meet
    /// later.
    pub(crate) async fn start(
        name: &str,
        count: usize,
        alarm: &Alarm,
        open: impl Fn() -> Result<C> + Clone + Send + 'static,
    ) -> Result<Self> {
        let (jobs, queue) = channel();
        let queue = Arc::new(Mutex::new(queue));
        let workers = Self {
            handle: Handle {
                jobs: Arc::new(Mutex::new(Some(jobs))),
            },
            threads: Mutex::default(),
        };
        let mut opened = Vec::with_capacity(count);
        for _ in 0..count {
            let (reply, answer) = oneshot::channel();
            let (open, queue, alarm) = (open.clone(), Arc::clone(&queue), alarm.clone());
            let thread = thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || match open() {
                    Ok(conn) => {
                        let _ = reply.send(Ok(()));
                        work(conn, open, &queue, &alarm);
                    }
                    Err(err) => {
                        let _ = reply.send(Err(err));
                    }
                })
                .map_err(|e| UsirError::internal(format!("archive: start a thread: {e}")))?;
            workers.threads().push(thread);
            opened.push(answer);
        }
        for answer in opened {
            answer.await.unwrap_or_else(|_| Err(stopped()))?;
        }
        Ok(workers)
    }
}

impl<C> Workers<C> {
    /// Takes no more jobs, waits for those that were handed over and closes the
    /// connections. Whoever calls it meanwhile waits as well. It blocks.
    pub(crate) fn close(&self) {
        *self.handle.jobs.lock().unwrap_or_else(PoisonError::into_inner) = None;
        for thread in self.threads().drain(..) {
            let _ = thread.join();
        }
    }

    fn threads(&self) -> MutexGuard<'_, Vec<JoinHandle<()>>> {
        self.threads.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<C> Handle<C> {
    /// One to no threads: every job fails.
    pub(crate) fn closed() -> Self {
        Self { jobs: Arc::default() }
    }

    /// Runs `job` on one of the threads. A job that has been handed over
    /// runs to its end even if the caller drops the future.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut C) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (reply, answer) = oneshot::channel();
        let job: Job<C> = Box::new(move |conn| {
            let result = job(conn);
            let spent = is_spent(&result);
            let _ = reply.send(result);
            spent
        });
        self.hand_over(job)?;
        answer.await.unwrap_or_else(|_| Err(stopped()))
    }

    /// Runs `job` on one of the threads, for which nobody waits. When they
    /// take no more, it does not run, and the answer is `false`.
    pub(crate) fn begin(&self, job: impl FnOnce(&mut C) -> Result<()> + Send + 'static) -> bool {
        self.hand_over(Box::new(move |conn| is_spent(&job(conn)))).is_ok()
    }

    /// Runs `job` on one of the threads, which then takes no other one until
    /// the answer is dropped. What is handed over meanwhile waits.
    pub(crate) async fn occupy(&self, job: impl FnOnce(&mut C) + Send + 'static) -> Result<Occupied> {
        let (occupied, until_dropped) = channel::<Infallible>();
        let (reply, answer) = oneshot::channel();
        let job: Job<C> = Box::new(move |conn| {
            job(conn);
            let _ = reply.send(());
            let _ = until_dropped.recv();
            false
        });
        self.hand_over(job)?;
        answer.await.map_err(|_| stopped())?;
        Ok(Occupied(occupied))
    }

    fn hand_over(&self, job: Job<C>) -> Result<()> {
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        let jobs = jobs.as_ref().ok_or_else(|| UsirError::closed("archive"))?;
        jobs.send(job).map_err(|_| stopped())
    }
}

/// One of the threads of [`Workers::occupy`] does nothing as long as this is
/// here. Closing the [`Workers`] waits for that.
pub(crate) struct Occupied(#[expect(dead_code, reason = "it is there to be dropped")] Sender<Infallible>);

impl<C> Drop for Workers<C> {
    fn drop(&mut self) {
        self.close();
    }
}

/// Runs jobs until the queue is closed and empty. Gets another connection
/// with `open` when one is spent, so that a damaged page takes nothing with
/// it that can still be read. That is when it raises the `alarm`.
fn work<C>(mut conn: C, open: impl Fn() -> Result<C>, queue: &Mutex<Receiver<Job<C>>>, alarm: &Alarm) {
    loop {
        // Only one thread waits here at a time; it lets go of the queue
        // before it runs the job.
        let next = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = next else {
            return;
        };
        // A job that panics rolls its transaction back and answers with
        // `stopped`; the archive goes on.
        let spent = catch_unwind(AssertUnwindSafe(|| job(&mut conn))).unwrap_or(false);
        if spent {
            alarm.raise();
            if let Ok(fresh) = open() {
                conn = fresh;
            }
        }
    }
}

fn stopped() -> UsirError {
    UsirError::internal("archive: the job did not finish")
}
