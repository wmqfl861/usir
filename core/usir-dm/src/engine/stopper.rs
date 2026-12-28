// SPDX-License-Identifier: AGPL-3.0-only

//! Work on the network that can be given up in the middle.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;

use futures::FutureExt;
use futures::future::{AbortHandle, Abortable, BoxFuture, poll_fn};

/// Work that the runner goes on with, until this is dropped: nothing of it is
/// left from then on, also when the runner does not come round to it for
/// some time.
pub(super) struct Stopper<T> {
    work: Arc<Mutex<Option<BoxFuture<'static, T>>>>,
    runner: AbortHandle,
}

impl<T: 'static> Stopper<T> {
    /// What stops `work`, and what the runner goes on with. That gives `None`
    /// when it was stopped.
    pub fn new(work: BoxFuture<'static, T>) -> (Self, BoxFuture<'static, Option<T>>) {
        let work = Arc::new(Mutex::new(Some(work)));
        let shared = work.clone();
        let goes_on = poll_fn(move |context| match &mut *locked(&shared) {
            Some(work) => work.poll_unpin(context),
            None => Poll::Pending,
        });
        let (runner, stopped) = AbortHandle::new_pair();
        let goes_on = Abortable::new(goes_on, stopped).map(Result::ok).boxed();
        (Self { work, runner }, goes_on)
    }
}

impl<T> Drop for Stopper<T> {
    fn drop(&mut self) {
        let work = locked(&self.work).take();
        drop(work);
        self.runner.abort();
    }
}

impl<T> fmt::Debug for Stopper<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Stopper")
    }
}

/// Nobody waits for the other here: the runner does one thing at a time.
fn locked<T>(work: &Mutex<T>) -> MutexGuard<'_, T> {
    work.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use futures::channel::oneshot;
    use futures::stream::FuturesUnordered;
    use futures::{StreamExt, TryFutureExt};

    use super::*;

    /// Work that ends with what comes, and has something until then.
    fn work() -> (BoxFuture<'static, u8>, oneshot::Sender<u8>, Weak<()>) {
        let ((ends, end), has) = (oneshot::channel(), Arc::new(()));
        let left = Arc::downgrade(&has);
        let work = async move {
            let given = end.unwrap_or_else(|_| 0).await;
            drop(has);
            given
        };
        (work.boxed(), ends, left)
    }

    #[test]
    fn what_is_stopped_is_gone_at_once() {
        for is_begun in [false, true] {
            let (work, ends, left) = work();
            let (stopper, goes_on) = Stopper::new(work);
            let mut runner = FuturesUnordered::from_iter([goes_on]);
            if is_begun {
                assert_eq!(runner.next().now_or_never(), None);
            }
            drop(stopper);
            assert_eq!(left.strong_count(), 0);
            assert!(ends.is_canceled());
            // The runner hears of it, and does not keep it for good.
            assert_eq!(runner.next().now_or_never(), Some(Some(None)));
        }
    }

    #[test]
    fn what_is_not_stopped_comes_to_its_end() {
        let (work, ends, _) = work();
        let (stopper, goes_on) = Stopper::new(work);
        let mut runner = FuturesUnordered::from_iter([goes_on]);
        assert_eq!(runner.next().now_or_never(), None);
        ends.send(7).unwrap();
        assert_eq!(runner.next().now_or_never(), Some(Some(Some(7))));
        drop(stopper);
    }
}
