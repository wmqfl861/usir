// SPDX-License-Identifier: AGPL-3.0-only

//! In-memory channels for the direct-chat protocol (WP5): a loopback pair of
//! [`Transport`]s, connectors that signal for real and hand out loopback
//! channels ([`FakeP2p`]), and face-to-face channels for migration
//! ([`FakeLocalNetwork`]).

mod connector;
mod local;

pub use connector::{
    FAKE_HOST_CANDIDATE, FAKE_RELAY_CANDIDATE, FAKE_SDP, FakeConnector, FakeP2p, FakeP2pConfig, FakeRoute,
};
pub use local::{FakeLocalConnector, FakeLocalNetwork};

use std::collections::VecDeque;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::{Either, select};
use tokio::sync::Notify;
use usir_types::transport::MAX_FRAME_LEN;
use usir_types::{Clock, ConnectionKind, Result, Rng, Timestamp, Transport, UsirError};

/// How the link between the two ends behaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkConditions {
    /// Time from sending a frame until it can be received, measured on the
    /// clock given to [`loopback_pair`].
    pub delay: Duration,
    /// Probability in `[0, 1]` that a frame is lost on the way. With 0 the
    /// link is reliable until it is disconnected.
    pub loss: f64,
}

impl Default for LinkConditions {
    fn default() -> Self {
        Self {
            delay: Duration::ZERO,
            loss: 0.0,
        }
    }
}

/// Counters of one direction of the link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    /// Frames accepted by `send`.
    pub sent: u64,
    /// Frames lost on the way because of [`LinkConditions::loss`].
    pub lost: u64,
    /// Frames lost because the link closed while they were in flight.
    pub dropped_on_close: u64,
}

/// Creates two connected ends and the test's handle on the link between
/// them. Delays run on `clock` (use `ManualClock`); losses draw from `rng`
/// (use `SeededRng` to replay them).
pub fn loopback_pair(clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> (LoopbackTransport, LoopbackTransport, LoopbackLink) {
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            open: true,
            conditions: LinkConditions::default(),
            kind: ConnectionKind::Direct,
            max_frame_len: MAX_FRAME_LEN,
            queues: [VecDeque::new(), VecDeque::new()],
            stats: [LinkStats::default(); 2],
        }),
        notify: [Notify::new(), Notify::new()],
        clock,
        rng,
    });
    (
        LoopbackTransport {
            shared: shared.clone(),
            side: 0,
        },
        LoopbackTransport {
            shared: shared.clone(),
            side: 1,
        },
        LoopbackLink { shared },
    )
}

struct Shared {
    state: Mutex<State>,
    /// Wakes the receiver of each side.
    notify: [Notify; 2],
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
}

struct State {
    open: bool,
    conditions: LinkConditions,
    kind: ConnectionKind,
    max_frame_len: usize,
    /// Frames on the way to each side, with the time they arrive.
    queues: [VecDeque<(Timestamp, Vec<u8>)>; 2],
    /// Counters by sending side.
    stats: [LinkStats; 2],
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn close(&self) {
        {
            let mut state = self.lock();
            state.open = false;
            for side in 0..2 {
                // Frames in the queue of a side were sent by the other side.
                let lost = state.queues[side].len() as u64;
                state.stats[1 - side].dropped_on_close += lost;
                state.queues[side].clear();
            }
        }
        for notify in &self.notify {
            notify.notify_waiters();
        }
    }
}

/// The test's handle on a link: change its conditions, break it, read its
/// counters.
#[derive(Clone)]
pub struct LoopbackLink {
    shared: Arc<Shared>,
}

impl LoopbackLink {
    /// New conditions for frames sent from now on.
    pub fn set_conditions(&self, conditions: LinkConditions) {
        self.shared.lock().conditions = conditions;
    }

    /// The conditions as they are now.
    pub fn conditions(&self) -> LinkConditions {
        self.shared.lock().conditions
    }

    /// The path both ends report from now on.
    pub fn set_connection_kind(&self, kind: ConnectionKind) {
        self.shared.lock().kind = kind;
    }

    /// The path both ends report now.
    pub fn connection_kind(&self) -> ConnectionKind {
        self.shared.lock().kind
    }

    /// The largest frame both ends accept from now on; [`MAX_FRAME_LEN`]
    /// at first, like the channels of C5.
    pub fn set_max_frame_len(&self, max_frame_len: usize) {
        self.shared.lock().max_frame_len = max_frame_len;
    }

    /// Whether the link is still up.
    pub fn is_open(&self) -> bool {
        self.shared.lock().open
    }

    /// Breaks the link, as when the network goes away: both ends close and
    /// frames in flight are lost.
    pub fn disconnect(&self) {
        self.shared.close();
    }

    /// Frames sent but not yet received, both directions.
    pub fn in_flight(&self) -> usize {
        let state = self.shared.lock();
        state.queues[0].len() + state.queues[1].len()
    }

    /// The counters of frames sent by end `side` (0 or 1, in the order
    /// [`loopback_pair`] returned the ends).
    pub fn stats(&self, side: usize) -> LinkStats {
        self.shared.lock().stats[side]
    }
}

/// One end of a [`loopback_pair`].
pub struct LoopbackTransport {
    shared: Arc<Shared>,
    side: usize,
}

#[async_trait]
impl Transport for LoopbackTransport {
    async fn send(&self, frame: Vec<u8>) -> Result<()> {
        let mut state = self.shared.lock();
        if !state.open {
            return Err(UsirError::closed("the loopback link is closed"));
        }
        if frame.len() > state.max_frame_len {
            return Err(UsirError::invalid_input(format!(
                "frame of {} bytes, at most {} allowed",
                frame.len(),
                state.max_frame_len
            )));
        }
        state.stats[self.side].sent += 1;
        let loss = state.conditions.loss;
        if loss > 0.0 && self.shared.rng.next_f64() < loss {
            state.stats[self.side].lost += 1;
            return Ok(());
        }
        let due = self.shared.clock.now().saturating_add(state.conditions.delay);
        state.queues[1 - self.side].push_back((due, frame));
        drop(state);
        self.shared.notify[1 - self.side].notify_waiters();
        Ok(())
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        loop {
            // Register for wake-ups before looking, so none is missed.
            let mut notified = pin!(self.shared.notify[self.side].notified());
            notified.as_mut().enable();
            let wait = {
                let mut state = self.shared.lock();
                if !state.open {
                    return Ok(None);
                }
                let now = self.shared.clock.now();
                match state.queues[self.side].front() {
                    Some((due, _)) if *due <= now => {
                        return Ok(state.queues[self.side].pop_front().map(|(_, frame)| frame));
                    }
                    Some((due, _)) => Some(due.saturating_duration_since(now)),
                    None => None,
                }
            };
            match wait {
                Some(delay) => {
                    let sleep = self.shared.clock.sleep(delay);
                    match select(sleep, notified).await {
                        Either::Left(_) | Either::Right(_) => {}
                    }
                }
                None => notified.await,
            }
        }
    }

    async fn close(&self) {
        self.shared.close();
    }

    fn is_open(&self) -> bool {
        self.shared.lock().open
    }

    fn connection_kind(&self) -> ConnectionKind {
        self.shared.lock().kind
    }

    fn max_frame_len(&self) -> usize {
        self.shared.lock().max_frame_len
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;

    use super::*;
    use crate::clock::ManualClock;
    use crate::platform::SeededRng;

    fn pair() -> (LoopbackTransport, LoopbackTransport, LoopbackLink, ManualClock) {
        let clock = ManualClock::default();
        let (a, b, link) = loopback_pair(Arc::new(clock.clone()), Arc::new(SeededRng::new(1)));
        (a, b, link, clock)
    }

    #[tokio::test]
    async fn frames_arrive_in_order() {
        let (a, b, _, _) = pair();
        for n in 0..3u8 {
            a.send(vec![n]).await.unwrap();
        }
        b.send(b"back".to_vec()).await.unwrap();
        for n in 0..3u8 {
            assert_eq!(b.recv().await.unwrap(), Some(vec![n]));
        }
        assert_eq!(a.recv().await.unwrap(), Some(b"back".to_vec()));
    }

    #[tokio::test]
    async fn recv_waits_for_a_frame() {
        let (a, b, _, _) = pair();
        let receiver = tokio::spawn(async move { b.recv().await });
        tokio::task::yield_now().await;
        a.send(vec![1]).await.unwrap();
        assert_eq!(receiver.await.unwrap().unwrap(), Some(vec![1]));
    }

    #[tokio::test]
    async fn delay_runs_on_the_clock() {
        let (a, b, link, clock) = pair();
        link.set_conditions(LinkConditions {
            delay: Duration::from_millis(300),
            loss: 0.0,
        });
        a.send(vec![7]).await.unwrap();
        let mut receive = b.recv().boxed();
        assert!(receive.as_mut().now_or_never().is_none());
        assert_eq!(link.in_flight(), 1);
        clock.advance(Duration::from_millis(299));
        assert!(receive.as_mut().now_or_never().is_none());
        clock.advance(Duration::from_millis(1));
        assert_eq!(receive.await.unwrap(), Some(vec![7]));
    }

    #[tokio::test]
    async fn loss_is_reproducible() {
        let run = || async {
            let (a, b, link, _) = pair();
            link.set_conditions(LinkConditions {
                delay: Duration::ZERO,
                loss: 0.5,
            });
            for n in 0..100u8 {
                a.send(vec![n]).await.unwrap();
            }
            a.close().await;
            let _ = b.recv().await;
            link.stats(0)
        };
        let first = run().await;
        assert_eq!(first, run().await);
        assert!(first.lost > 20 && first.lost < 80, "{first:?}");
        assert_eq!(first.sent, 100);
    }

    #[tokio::test]
    async fn disconnect_loses_frames_in_flight() {
        let (a, b, link, _) = pair();
        link.set_conditions(LinkConditions {
            delay: Duration::from_secs(1),
            loss: 0.0,
        });
        a.send(vec![1]).await.unwrap();
        let receiver = tokio::spawn(async move { (b.recv().await, b.is_open()) });
        tokio::task::yield_now().await;
        link.disconnect();
        assert_eq!(receiver.await.unwrap(), (Ok(None), false));
        assert_eq!(link.stats(0).dropped_on_close, 1);
        assert!(!a.is_open());
        assert_eq!(
            a.send(vec![2]).await.unwrap_err().code,
            usir_types::error::codes::CLOSED
        );
    }

    #[tokio::test]
    async fn frames_larger_than_the_limit_are_refused() {
        let (a, b, link, _) = pair();
        assert_eq!(a.max_frame_len(), MAX_FRAME_LEN);
        a.send(vec![0; MAX_FRAME_LEN]).await.unwrap();
        let err = a.send(vec![0; MAX_FRAME_LEN + 1]).await.unwrap_err();
        assert_eq!(err.code, usir_types::error::codes::INVALID_INPUT);
        link.set_max_frame_len(4);
        assert_eq!(b.max_frame_len(), 4);
        assert!(b.send(vec![0; 5]).await.is_err());
        assert_eq!(link.stats(0).sent, 1, "refused frames are not counted");
        assert!(link.is_open());
    }

    #[tokio::test]
    async fn reports_the_connection_kind() {
        let (a, b, link, _) = pair();
        assert_eq!(a.connection_kind(), ConnectionKind::Direct);
        link.set_connection_kind(ConnectionKind::Relayed);
        assert_eq!(b.connection_kind(), ConnectionKind::Relayed);
    }
}
