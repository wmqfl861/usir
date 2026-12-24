// SPDX-License-Identifier: AGPL-3.0-only

//! Threads that own SQLite connections. SQLite blocks, so its calls never
//! run on the caller's executor.

use std::convert::Infallible;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use futures::channel::oneshot;
use rusqlite::Connection;
use usir_types::archive::codes;
use usir_types::{Result, UsirError};

/// Answers whether the connection is spent: one damaged page in the file,
/// and SQLCipher refuses every page on that connection from then on.
type Job = Box<dyn FnOnce(&mut Connection) -> bool + Send>;

/// Threads that take jobs from one queue, each with a connection of its own.
pub(crate) struct Workers {
    /// `None` only while dropping.
    jobs: Option<Sender<Job>>,
    threads: Vec<JoinHandle<()>>,
}

impl Workers {
    /// Starts `count` threads. Each opens its connection with `open`; fails
    /// if one of them cannot.
    pub(crate) async fn start(
        name: &str,
        count: usize,
        open: impl Fn() -> Result<Connection> + Clone + Send + 'static,
    ) -> Result<Self> {
        let (jobs, queue) = channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));
        let mut workers = Self {
            jobs: Some(jobs),
            threads: Vec::with_capacity(count),
        };
        let mut opened = Vec::with_capacity(count);
        for _ in 0..count {
            let (reply, answer) = oneshot::channel();
            let (open, queue) = (open.clone(), Arc::clone(&queue));
            let thread = thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || match open() {
                    Ok(conn) => {
                        let _ = reply.send(Ok(()));
                        work(conn, open, &queue);
                    }
                    Err(err) => {
                        let _ = reply.send(Err(err));
                    }
                })
                .map_err(|e| UsirError::internal(format!("archive: start a thread: {e}")))?;
            workers.threads.push(thread);
            opened.push(answer);
        }
        for answer in opened {
            answer.await.unwrap_or_else(|_| Err(stopped()))?;
        }
        Ok(workers)
    }

    /// Runs `job` on one of the threads. A job that has been handed over
    /// runs to its end even if the caller drops the future.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (reply, answer) = oneshot::channel();
        let job: Job = Box::new(move |conn| {
            let result = job(conn);
            let spent = result.as_ref().is_err_and(|e| e.code == codes::UNREADABLE);
            let _ = reply.send(result);
            spent
        });
        self.hand_over(job)?;
        answer.await.unwrap_or_else(|_| Err(stopped()))
    }

    /// Runs `job` on one of the threads, which then takes no other one until
    /// the answer is dropped. What is handed over meanwhile waits.
    pub(crate) async fn occupy(&self, job: impl FnOnce(&mut Connection) + Send + 'static) -> Result<Occupied> {
        let (occupied, until_dropped) = channel::<Infallible>();
        let (reply, answer) = oneshot::channel();
        let job: Job = Box::new(move |conn| {
            job(conn);
            let _ = reply.send(());
            let _ = until_dropped.recv();
            false
        });
        self.hand_over(job)?;
        answer.await.map_err(|_| stopped())?;
        Ok(Occupied(occupied))
    }

    fn hand_over(&self, job: Job) -> Result<()> {
        let taken = self.jobs.as_ref().and_then(|jobs| jobs.send(job).ok());
        taken.ok_or_else(stopped)
    }
}

/// One of the threads of [`Workers::occupy`] does nothing as long as this is
/// here. Dropping the [`Workers`] waits for that.
pub(crate) struct Occupied(#[expect(dead_code, reason = "it is there to be dropped")] Sender<Infallible>);

impl Drop for Workers {
    /// Waits for the jobs that were handed over, then closes the
    /// connections.
    fn drop(&mut self) {
        self.jobs = None;
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Runs jobs until the queue is closed and empty. Gets another connection
/// with `open` when one is spent, so that a damaged page takes nothing with
/// it that can still be read.
fn work(mut conn: Connection, open: impl Fn() -> Result<Connection>, queue: &Mutex<Receiver<Job>>) {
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
        if spent && let Ok(fresh) = open() {
            conn = fresh;
        }
    }
}

fn stopped() -> UsirError {
    UsirError::internal("archive: the job did not finish")
}
