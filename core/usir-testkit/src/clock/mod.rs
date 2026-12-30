// SPDX-License-Identifier: AGPL-3.0-only

//! A clock that tests move by hand (WP3).

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use async_trait::async_trait;
use usir_types::{Clock, Timestamp};

/// A [`Clock`] that only moves when the test says so, so timeouts and
/// retries are tested without real waiting.
///
/// Clones share the same time. Moving the clock wakes the sleepers whose
/// deadline has passed, earliest deadline first; a woken task that sleeps
/// again is not woken a second time by the same call, so advance in steps
/// to drive periodic work.
#[derive(Clone)]
pub struct ManualClock {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    now: Timestamp,
    next_id: u64,
    /// Pending sleeps by (deadline, id). The waker is the last one polled.
    sleepers: BTreeMap<(Timestamp, u64), Waker>,
}

impl ManualClock {
    /// 2026-01-01T00:00:00Z, the default start.
    pub const DEFAULT_START: Timestamp = Timestamp::from_millis(1_767_225_600_000);

    /// A clock at `start`.
    pub fn new(start: Timestamp) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                now: start,
                next_id: 0,
                sleepers: BTreeMap::new(),
            })),
        }
    }

    /// Moves the clock forward by `duration`.
    pub fn advance(&self, duration: Duration) {
        let target = self.lock().now.saturating_add(duration);
        self.set(target);
    }

    /// Sets the time, forward or backward. Going backward wakes nobody,
    /// like a wall clock set back.
    pub fn set(&self, now: Timestamp) {
        let woken = {
            let mut inner = self.lock();
            inner.now = now;
            let due: Vec<_> = inner.sleepers.range(..=(now, u64::MAX)).map(|(key, _)| *key).collect();
            due.into_iter()
                .filter_map(|key| inner.sleepers.remove(&key))
                .collect::<Vec<_>>()
        };
        for waker in woken {
            waker.wake();
        }
    }

    /// Moves the clock to the earliest pending deadline and wakes the
    /// sleepers due then. Returns that deadline, or `None` if nobody sleeps.
    pub fn advance_to_next(&self) -> Option<Timestamp> {
        let next = self.next_deadline()?;
        self.set(next);
        Some(next)
    }

    /// The earliest pending deadline.
    pub fn next_deadline(&self) -> Option<Timestamp> {
        self.lock().sleepers.keys().next().map(|(deadline, _)| *deadline)
    }

    /// How many sleeps are pending. A sleep counts from its first poll, so a
    /// test can wait until a task has started sleeping before moving time.
    pub fn pending_sleeps(&self) -> usize {
        self.lock().sleepers.len()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for ManualClock {
    fn default() -> Self {
        Self::new(Self::DEFAULT_START)
    }
}

#[async_trait]
impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        self.lock().now
    }

    async fn sleep(&self, duration: Duration) {
        Sleep {
            clock: self.clone(),
            duration,
            key: None,
        }
        .await;
    }
}

/// The clock of a phone, which its user can set wrong. The sleeps and the
/// uptime go by the one behind it, which is right.
///
/// Clones are the clock of the same phone.
#[derive(Clone)]
pub struct PhoneClock {
    right: Arc<dyn Clock>,
    ahead: Arc<AtomicI64>,
}

impl PhoneClock {
    /// One that shows the time of `right` until somebody sets it.
    pub fn new(right: Arc<dyn Clock>) -> Self {
        Self {
            right,
            ahead: Arc::default(),
        }
    }

    /// The user sets it to so many minutes ahead of the right time, or behind
    /// it when `minutes` is negative.
    pub fn set_ahead(&self, minutes: i64) {
        self.ahead.store(minutes * 60 * 1000, Ordering::SeqCst);
    }
}

#[async_trait]
impl Clock for PhoneClock {
    fn now(&self) -> Timestamp {
        let ahead = self.ahead.load(Ordering::SeqCst);
        Timestamp::from_millis(self.right.now().as_millis().saturating_add(ahead))
    }

    fn uptime(&self) -> Duration {
        self.right.uptime()
    }

    async fn sleep(&self, duration: Duration) {
        self.right.sleep(duration).await;
    }
}

/// One pending sleep. The deadline is fixed at the first poll.
struct Sleep {
    clock: ManualClock,
    duration: Duration,
    key: Option<(Timestamp, u64)>,
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let clock = self.clock.clone();
        let mut inner = clock.lock();
        let key = match self.key {
            Some(key) => key,
            None => {
                let key = (inner.now.saturating_add(self.duration), inner.next_id);
                inner.next_id += 1;
                self.key = Some(key);
                key
            }
        };
        if inner.now >= key.0 {
            inner.sleepers.remove(&key);
            Poll::Ready(())
        } else {
            inner.sleepers.insert(key, cx.waker().clone());
            Poll::Pending
        }
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if let Some(key) = self.key {
            self.clock.lock().sleepers.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures::FutureExt;

    use super::*;

    #[test]
    fn sleep_waits_for_advance() {
        let clock = ManualClock::default();
        let mut sleep = clock.sleep(Duration::from_secs(5)).boxed();
        assert!(sleep.as_mut().now_or_never().is_none());
        assert_eq!(clock.pending_sleeps(), 1);
        assert_eq!(
            clock.next_deadline(),
            Some(ManualClock::DEFAULT_START + Duration::from_secs(5))
        );

        clock.advance(Duration::from_secs(4));
        assert!(sleep.as_mut().now_or_never().is_none());
        clock.advance(Duration::from_secs(1));
        assert!(sleep.as_mut().now_or_never().is_some());
        assert_eq!(clock.pending_sleeps(), 0);
    }

    #[test]
    fn zero_sleep_is_ready_and_dropped_sleep_is_forgotten() {
        let clock = ManualClock::default();
        assert!(clock.sleep(Duration::ZERO).now_or_never().is_some());
        let mut sleep = clock.sleep(Duration::from_secs(1)).boxed();
        assert!(sleep.as_mut().now_or_never().is_none());
        drop(sleep);
        assert_eq!(clock.pending_sleeps(), 0);
    }

    #[test]
    fn wakes_in_deadline_order() {
        let clock = ManualClock::default();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut pool = futures::executor::LocalPool::new();
        let spawner = pool.spawner();
        for (name, secs) in [("late", 3), ("early", 1), ("middle", 2)] {
            let clock = clock.clone();
            let order = order.clone();
            futures::task::LocalSpawnExt::spawn_local(&spawner, async move {
                clock.sleep(Duration::from_secs(secs)).await;
                order.lock().unwrap().push(name);
            })
            .unwrap();
        }
        pool.run_until_stalled();
        assert_eq!(clock.pending_sleeps(), 3);

        clock.advance(Duration::from_secs(10));
        pool.run_until_stalled();
        assert_eq!(*order.lock().unwrap(), ["early", "middle", "late"]);
    }

    #[test]
    fn advance_to_next_steps_through_deadlines() {
        let clock = ManualClock::default();
        let ticks = Arc::new(AtomicUsize::new(0));
        let mut pool = futures::executor::LocalPool::new();
        {
            let clock = clock.clone();
            let ticks = ticks.clone();
            futures::task::LocalSpawnExt::spawn_local(&pool.spawner(), async move {
                loop {
                    clock.sleep(Duration::from_secs(1)).await;
                    ticks.fetch_add(1, Ordering::SeqCst);
                }
            })
            .unwrap();
        }
        pool.run_until_stalled();
        for _ in 0..3 {
            clock.advance_to_next();
            pool.run_until_stalled();
        }
        assert_eq!(ticks.load(Ordering::SeqCst), 3);
        assert_eq!(clock.now(), ManualClock::DEFAULT_START + Duration::from_secs(3));
    }

    #[test]
    fn setting_back_wakes_nobody() {
        let clock = ManualClock::default();
        let mut sleep = clock.sleep(Duration::from_secs(1)).boxed();
        assert!(sleep.as_mut().now_or_never().is_none());
        clock.set(Timestamp::UNIX_EPOCH);
        assert!(sleep.as_mut().now_or_never().is_none());
        assert_eq!(clock.now(), Timestamp::UNIX_EPOCH);
    }
}
