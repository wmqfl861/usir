// SPDX-License-Identifier: AGPL-3.0-only

//! The inside of [`crate::api::task::TaskHandle`], kept out of `api` so
//! that the bindings do not see it.

use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::watch;
use usir_types::error::codes;
use usir_types::{ErrorKind, UsirError};

use crate::api::task::TaskProgress;
use crate::frb_generated::StreamSink;

/// What a task handle and its reporter share.
pub(crate) struct TaskShared {
    state: Mutex<TaskState>,
    cancelled: watch::Sender<bool>,
    outcome: watch::Sender<Option<Result<(), UsirError>>>,
}

#[derive(Default)]
struct TaskState {
    sinks: Vec<StreamSink<TaskProgress>>,
    latest: Option<TaskProgress>,
    ended: bool,
}

impl TaskShared {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(TaskState::default()),
            cancelled: watch::Sender::new(false),
            outcome: watch::Sender::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, TaskState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Sends the latest progress, then every update until the end. After
    /// the end the sink is dropped, which closes the Dart stream.
    pub(crate) fn subscribe(&self, sink: StreamSink<TaskProgress>) {
        let mut state = self.lock();
        if let Some(latest) = &state.latest
            && sink.add(latest.clone()).is_err()
        {
            return;
        }
        if !state.ended {
            state.sinks.push(sink);
        }
    }

    #[cfg(test)]
    pub(crate) fn latest(&self) -> Option<TaskProgress> {
        self.lock().latest.clone()
    }

    /// Sends a progress update to every listener.
    pub(crate) fn progress(&self, progress: TaskProgress) {
        let mut state = self.lock();
        state.sinks.retain(|sink| sink.add(progress.clone()).is_ok());
        state.latest = Some(progress);
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.send_replace(true);
    }

    /// Whether the app asked the task to stop.
    pub(crate) fn is_cancelled(&self) -> bool {
        *self.cancelled.borrow()
    }

    /// The outcome, once the task has ended.
    pub(crate) async fn outcome(&self) -> Result<(), UsirError> {
        let mut outcome = self.outcome.subscribe();
        let ended = outcome
            .wait_for(Option::is_some)
            .await
            .map_err(|_| UsirError::internal("the task is gone"))?;
        match &*ended {
            Some(outcome) => outcome.clone(),
            None => Err(UsirError::internal("the task has no outcome")),
        }
    }
}

/// The operation's side of a task handle. Dropping it without
/// [`TaskReporter::finish`] ends the task with an internal error.
pub(crate) struct TaskReporter {
    shared: Arc<TaskShared>,
    finished: bool,
}

impl TaskReporter {
    pub(crate) fn new(shared: Arc<TaskShared>) -> Self {
        Self {
            shared,
            finished: false,
        }
    }

    /// Sends a progress update to every listener.
    pub(crate) fn progress(&self, progress: TaskProgress) {
        self.shared.progress(progress);
    }

    /// Whether the app asked the task to stop.
    pub(crate) fn is_cancelled(&self) -> bool {
        self.shared.is_cancelled()
    }

    /// The task, for what says how far it is and cannot have this.
    pub(crate) fn task(&self) -> Arc<TaskShared> {
        Arc::clone(&self.shared)
    }

    /// Completes once the app asks the task to stop.
    pub(crate) async fn cancelled(&self) {
        let mut cancelled = self.shared.cancelled.subscribe();
        // The sender lives as long as `self`, so this only ends on cancel.
        let _ = cancelled.wait_for(|cancelled| *cancelled).await;
    }

    /// Ends the task. A task that stops after a cancel ends with
    /// [`cancelled_error`].
    pub(crate) fn finish(mut self, outcome: Result<(), UsirError>) {
        self.end(outcome);
    }
}

impl TaskReporter {
    fn end(&mut self, outcome: Result<(), UsirError>) {
        if self.finished {
            return;
        }
        self.finished = true;
        {
            let mut state = self.shared.lock();
            state.ended = true;
            // Dropping the sinks closes the progress streams.
            state.sinks.clear();
        }
        self.shared.outcome.send_replace(Some(outcome));
    }
}

impl Drop for TaskReporter {
    fn drop(&mut self) {
        self.end(Err(UsirError::internal("the task ended without an outcome")));
    }
}

/// The error a task ends with when it stops after a cancel.
pub(crate) fn cancelled_error() -> UsirError {
    UsirError::new(ErrorKind::Cancelled, codes::CANCELLED, "cancelled by the app")
}
