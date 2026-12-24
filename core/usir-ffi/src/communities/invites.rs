// SPDX-License-Identifier: AGPL-3.0-only

//! The batches of invitations that the owner or an admin starts, as tasks of
//! the app.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use usir_community::Sent;
use usir_community::flows::{Progress, Reporter, Step};
use usir_core::online::InUse;
use usir_types::{Result, UserId};

use crate::api::community::{InviteBatch, InviteStop};
use crate::api::task::{TaskHandle, TaskProgress, TaskReporter};
use crate::core::Core;

/// How the invitations of each member went, once the task has ended.
pub(crate) type Batches = Arc<Mutex<Vec<InviteBatch>>>;

/// Starts `work`, which invites members and gives how that went for each. It
/// goes on whether or not the app keeps the task, until the login ends.
pub(crate) fn start<F>(core: &Core, work: impl FnOnce(InUse, Arc<Told>) -> F + Send + 'static) -> (TaskHandle, Batches)
where
    F: Future<Output = Result<Vec<(UserId, Sent)>>> + Send + 'static,
{
    let (task, reporter) = TaskHandle::start();
    let (batches, told) = (Batches::default(), Arc::new(Told(reporter)));
    let reporter = told.clone();
    let work = core
        .online
        .with(|modules| async move { work(modules.communities.engine().await, reporter).await });
    let sent = batches.clone();
    core.runtime.spawn(async move {
        let done = work.await.map(|members| {
            let batches = members.into_iter().map(|(user, sent)| batch(user, sent));
            *sent.lock().unwrap_or_else(PoisonError::into_inner) = batches.collect();
        });
        // The one that the work had went with it.
        if let Some(Told(reporter)) = Arc::into_inner(told) {
            reporter.finish(done);
        }
    });
    (task, batches)
}

fn batch(user: UserId, sent: Sent) -> InviteBatch {
    InviteBatch {
        user_id: user.into_string(),
        invited: sent.invited,
        stopped: sent.stopped.map(|(channel, error)| InviteStop { channel, error }),
    }
}

/// The app, which hears how far the invitations are and can stop them.
pub(crate) struct Told(TaskReporter);

#[async_trait]
impl Reporter for Told {
    fn progress(&self, progress: Progress) {
        self.0.progress(shown(progress));
    }

    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    async fn cancelled(&self) {
        self.0.cancelled().await;
    }
}

fn shown(progress: Progress) -> TaskProgress {
    let stage = match progress.step {
        Step::Space => "space",
        Step::Channels => "channels",
        Step::RateLimited(_) => "rate_limited",
    };
    TaskProgress {
        done: progress.done as u64,
        total: Some(progress.total as u64),
        stage: stage.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use usir_types::UsirError;

    use super::*;

    #[test]
    fn a_task_says_what_it_is_at() {
        let second = Duration::from_secs(1);
        for (step, stage) in [
            (Step::Space, "space"),
            (Step::Channels, "channels"),
            (Step::RateLimited(second), "rate_limited"),
        ] {
            let progress = Progress {
                step,
                done: 1,
                total: 4,
            };
            let expected = TaskProgress {
                done: 1,
                total: Some(4),
                stage: stage.to_owned(),
            };
            assert_eq!(shown(progress), expected);
        }
    }

    #[test]
    fn a_batch_says_where_it_stopped_and_why() {
        let user = UserId::new("@bob:hs1.usir.test");
        let (invited, error) = (vec!["announcements".to_owned()], UsirError::no_session());
        let sent = Sent {
            invited: invited.clone(),
            stopped: Some(("files".to_owned(), error.clone())),
            ..Sent::default()
        };
        let expected = InviteBatch {
            user_id: user.as_str().to_owned(),
            invited,
            stopped: Some(InviteStop {
                channel: "files".to_owned(),
                error,
            }),
        };
        assert_eq!(batch(user, sent), expected);
    }
}
