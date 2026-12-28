// SPDX-License-Identifier: AGPL-3.0-only

//! Long operations such as an export, an upload or a migration. The
//! function that starts one returns a task object at once; the app shows
//! the progress, may cancel the task and waits for the end:
//!
//! - `progress(sink)`: the latest progress first, then every update until
//!   the task ends, when the stream closes;
//! - `cancel()`: asks the task to stop; it then ends with
//!   `ErrorKind::Cancelled`;
//! - `wait()`: the outcome, once the task has ended.
//!
//! [`TaskHandle`] is that object for tasks whose outcome is success or an
//! error. The interface object that starts a task makes the pair with
//! [`TaskHandle::start`], returns the handle and runs the operation with
//! the [`TaskReporter`]. A task with a result value gets its own opaque
//! object in the definer's file, with the same three methods and `wait`
//! returning the value.
//!
//! The parts the bindings must not see live in `crate::task`: the code
//! generator would, for example, turn a `#[derive(Default)]` anywhere in
//! this module into a static method in Dart.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::frb_generated::StreamSink;
pub(crate) use crate::task::TaskReporter;
use crate::task::TaskShared;

/// How far a task has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskProgress {
    /// Units done, for example bytes.
    pub done: u64,
    /// All units, if known.
    pub total: Option<u64>,
    /// The step the task is in, a fixed identifier for the app's texts.
    pub stage: String,
}

/// A running long operation.
#[frb(opaque)]
pub struct TaskHandle {
    shared: Arc<TaskShared>,
}

impl TaskHandle {
    /// A new task: the handle for the app and the reporter for the
    /// operation.
    pub(crate) fn start() -> (TaskHandle, TaskReporter) {
        let shared = Arc::new(TaskShared::new());
        (TaskHandle { shared: shared.clone() }, TaskReporter::new(shared))
    }

    /// The latest progress, for the tests, which have no Dart to follow it.
    #[cfg(test)]
    pub(crate) fn latest(&self) -> Option<TaskProgress> {
        self.shared.latest()
    }

    /// Progress updates until the task ends.
    pub fn progress(&self, sink: StreamSink<TaskProgress>) -> Result<(), UsirError> {
        self.shared.subscribe(sink);
        Ok(())
    }

    /// Asks the task to stop; it then ends with `ErrorKind::Cancelled`.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.shared.cancel();
        Ok(())
    }

    /// Waits until the task ends and gives its outcome.
    pub async fn wait(&self) -> Result<(), UsirError> {
        self.shared.outcome().await
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use usir_types::ErrorKind;
    use usir_types::error::codes;

    use super::*;
    use crate::task::cancelled_error;

    #[test]
    fn wait_gives_the_outcome() {
        let (handle, reporter) = TaskHandle::start();
        reporter.progress(TaskProgress {
            done: 1,
            total: Some(2),
            stage: "copy".into(),
        });
        let waiter = std::thread::spawn(move || block_on(handle.wait()));
        reporter.finish(Ok(()));
        assert_eq!(waiter.join().unwrap(), Ok(()));
    }

    #[test]
    fn cancel_reaches_the_operation() {
        let (handle, reporter) = TaskHandle::start();
        assert!(!reporter.is_cancelled());
        block_on(handle.cancel()).unwrap();
        block_on(reporter.cancelled());
        assert!(reporter.is_cancelled());
        reporter.finish(Err(cancelled_error()));
        assert_eq!(block_on(handle.wait()).unwrap_err().kind, ErrorKind::Cancelled);
        // Waiting again gives the same outcome.
        assert_eq!(block_on(handle.wait()).unwrap_err().code, codes::CANCELLED);
    }

    #[test]
    fn a_dropped_reporter_ends_the_task() {
        let (handle, reporter) = TaskHandle::start();
        drop(reporter);
        assert_eq!(block_on(handle.wait()).unwrap_err().kind, ErrorKind::Internal);
    }
}
