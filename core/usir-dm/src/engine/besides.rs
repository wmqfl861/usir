// SPDX-License-Identifier: AGPL-3.0-only

//! What the engine has going on besides the one thing that it does.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::pin::{Pin, pin};
use std::task::{Context, Poll};

use futures::future::BoxFuture;
use futures::stream::{FusedStream, FuturesUnordered, Stream, StreamExt};

use super::channels::Happened;
use super::jobs::Done;

/// The steps that need the network, and those of the channels.
#[derive(Default)]
pub(super) struct Besides {
    pub jobs: Steps<Done>,
    /// `None` is the end of a step that nobody waits for.
    pub channels: Steps<Option<Happened>>,
}

impl Besides {
    /// What `own` gives, which is what the engine itself does. Whenever that
    /// has to wait, all of this goes on.
    ///
    /// Otherwise both could wait for ever, and everybody else with them: they
    /// use the same stores, and a lock that goes to whoever asked first goes
    /// to a step as well that nobody polls. The stores of matrix-sdk have
    /// such locks.
    pub async fn go_on_during<T>(&mut self, own: impl Future<Output = T>) -> T {
        let mut own = pin!(own);
        poll_fn(|context| {
            let done = own.as_mut().poll(context);
            if done.is_pending() {
                self.jobs.go_on(context);
                self.channels.go_on(context);
            }
            done
        })
        .await
    }
}

/// Steps that go on together, and give what came of each as it ends.
pub(super) struct Steps<T> {
    under_way: FuturesUnordered<BoxFuture<'static, T>>,
    /// What came of those that ended while the engine did something else.
    ended: VecDeque<T>,
}

impl<T> Default for Steps<T> {
    fn default() -> Self {
        Self {
            under_way: FuturesUnordered::new(),
            ended: VecDeque::new(),
        }
    }
}

impl<T> Steps<T> {
    pub fn extend(&mut self, steps: impl IntoIterator<Item = BoxFuture<'static, T>>) {
        self.under_way.extend(steps);
    }

    fn go_on(&mut self, context: &mut Context<'_>) {
        while let Poll::Ready(Some(ended)) = self.under_way.poll_next_unpin(context) {
            self.ended.push_back(ended);
        }
    }
}

impl<T: Unpin> Stream for Steps<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<T>> {
        match self.ended.pop_front() {
            Some(ended) => Poll::Ready(Some(ended)),
            None => self.under_way.poll_next_unpin(context),
        }
    }
}

impl<T: Unpin> FusedStream for Steps<T> {
    fn is_terminated(&self) -> bool {
        self.ended.is_empty() && self.under_way.is_terminated()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures::FutureExt;
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt;
    use tokio::sync::Mutex;

    use super::*;

    #[test]
    fn a_step_lets_go_of_what_the_engine_waits_for() {
        let store = Arc::new(Mutex::new(0));
        let visit = |store: Arc<Mutex<u32>>| async move {
            *store.lock().await += 1;
            None
        };
        let mut besides = Besides::default();
        besides
            .channels
            .extend([visit(store.clone()).boxed(), visit(store.clone()).boxed()]);
        // Both wait for the lock, and the first one gets it.
        let held = store.clone().try_lock_owned().unwrap();
        assert!(besides.channels.next().now_or_never().is_none());
        drop(held);

        let mut pool = LocalPool::new();
        let engine = async move {
            let visits = besides.go_on_during(async { *store.lock().await }).await;
            (visits, besides)
        };
        let engine = pool.spawner().spawn_local_with_handle(engine).unwrap();
        pool.run_until_stalled();
        let (visits, mut besides) = engine.now_or_never().expect("it waits for ever");
        assert_eq!(visits, 2);

        // What came of them is there all the same.
        let ended = besides.channels.by_ref().collect::<Vec<_>>().now_or_never();
        assert_eq!(ended.unwrap().len(), 2);
        assert!(besides.channels.is_terminated());
    }
}
