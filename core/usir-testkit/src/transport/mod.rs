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
use usir_types::transport::{FILE_WINDOW, MAX_FRAME_LEN};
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
    /// How many bytes a second go on the channel for files, one frame after
    /// the other. `None` when they take no time.
    pub speed: Option<u64>,
}

impl Default for LinkConditions {
    fn default() -> Self {
        Self {
            delay: Duration::ZERO,
            loss: 0.0,
            speed: None,
        }
    }
}

/// Counters of one direction of the link, for both channels together.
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
/// (use `SeededRng` to replay them). Each end has a channel for files, and
/// panics when more than [`FILE_WINDOW`] frames wait there.
pub fn loopback_pair(clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> (LoopbackTransport, LoopbackTransport, LoopbackLink) {
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            open: true,
            conditions: LinkConditions::default(),
            kind: ConnectionKind::Direct,
            max_frame_len: MAX_FRAME_LEN,
            queues: Default::default(),
            free: [Timestamp::UNIX_EPOCH; 2],
            stalled: [false; 2],
            stats: [LinkStats::default(); 2],
        }),
        notify: Default::default(),
        clock,
        rng,
    });
    let end = |side| {
        let of = |channel, files| LoopbackTransport {
            shared: shared.clone(),
            side,
            channel,
            files,
        };
        of(MESSAGES, Some(Arc::new(of(FILES, None))))
    };
    (end(0), end(1), LoopbackLink { shared: shared.clone() })
}

/// The channels of a link.
const MESSAGES: usize = 0;
const FILES: usize = 1;

/// Frames, with the time they arrive.
type Queue = VecDeque<(Timestamp, Vec<u8>)>;

struct Shared {
    state: Mutex<State>,
    /// Wakes the receiver of each side, by channel.
    notify: [[Notify; 2]; 2],
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
}

struct State {
    open: bool,
    conditions: LinkConditions,
    kind: ConnectionKind,
    max_frame_len: usize,
    /// Frames on the way to each side, by channel.
    queues: [[Queue; 2]; 2],
    /// When the channel for files is done with what each side has sent, if
    /// that takes time.
    free: [Timestamp; 2],
    /// Whether nothing arrives of what a side sends.
    stalled: [bool; 2],
    /// Counters by sending side.
    stats: [LinkStats; 2],
}

impl LinkConditions {
    /// How long a frame keeps the channel for files busy.
    fn takes(&self, frame: &[u8]) -> Duration {
        let speed = self.speed.map_or(u64::MAX, |speed| speed.max(1));
        Duration::from_millis(frame.len() as u64 * 1000 / speed)
    }
}

impl State {
    /// The speed of the channel for files has changed.
    fn go_on(&mut self, now: Timestamp) {
        for side in 0..2 {
            let mut free = now;
            for (due, frame) in &mut self.queues[FILES][1 - side] {
                if *due > now {
                    free = free.saturating_add(self.conditions.takes(frame));
                    *due = free.saturating_add(self.conditions.delay);
                }
            }
            self.free[side] = free;
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn close(&self) {
        {
            let mut state = self.lock();
            state.open = false;
            for (channel, side) in [(MESSAGES, 0), (MESSAGES, 1), (FILES, 0), (FILES, 1)] {
                // Frames in the queue of a side were sent by the other side.
                let lost = state.queues[channel][side].len() as u64;
                state.stats[1 - side].dropped_on_close += lost;
                state.queues[channel][side].clear();
            }
        }
        self.wake();
    }

    fn wake(&self) {
        for notify in self.notify.iter().flatten() {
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
    /// New conditions for frames sent from now on. What still waits for its
    /// turn on the channel for files goes at the new speed, too.
    pub fn set_conditions(&self, conditions: LinkConditions) {
        let now = self.shared.clock.now();
        {
            let mut state = self.shared.lock();
            let before = std::mem::replace(&mut state.conditions, conditions);
            if before.speed != conditions.speed {
                state.go_on(now);
            }
        }
        self.shared.wake();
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

    /// While `stalled`, nothing arrives of what end `side` sends, as when a
    /// network is gone for a while. All of it does afterwards, unless the link
    /// closed: a channel loses nothing on the way.
    pub fn stall(&self, side: usize, stalled: bool) {
        self.shared.lock().stalled[side] = stalled;
        self.shared.wake();
    }

    /// Whether nothing arrives in one of the directions, or in both.
    pub fn is_stalled(&self) -> bool {
        self.shared.lock().stalled.contains(&true)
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

    /// Frames sent but not yet received, both directions and channels.
    pub fn in_flight(&self) -> usize {
        self.shared.lock().queues.iter().flatten().map(VecDeque::len).sum()
    }

    /// The counters of frames sent by end `side` (0 or 1, in the order
    /// [`loopback_pair`] returned the ends).
    pub fn stats(&self, side: usize) -> LinkStats {
        self.shared.lock().stats[side]
    }
}

/// One end of a [`loopback_pair`], or the channel for files beside it.
pub struct LoopbackTransport {
    shared: Arc<Shared>,
    side: usize,
    channel: usize,
    files: Option<Arc<LoopbackTransport>>,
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
        let mut leaves = self.shared.clock.now();
        if self.channel == FILES {
            let begins = leaves.max(state.free[self.side]);
            leaves = begins.saturating_add(state.conditions.takes(&frame));
            state.free[self.side] = leaves;
        }
        let due = leaves.saturating_add(state.conditions.delay);
        let queue = &mut state.queues[self.channel][1 - self.side];
        queue.push_back((due, frame));
        let waiting = queue.len();
        assert!(
            self.channel != FILES || waiting <= FILE_WINDOW,
            "{waiting} frames wait on the channel for files"
        );
        drop(state);
        self.shared.notify[self.channel][1 - self.side].notify_waiters();
        Ok(())
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        loop {
            // Register for wake-ups before looking, so none is missed.
            let mut notified = pin!(self.shared.notify[self.channel][self.side].notified());
            notified.as_mut().enable();
            let wait = {
                let mut state = self.shared.lock();
                if !state.open {
                    return Ok(None);
                }
                let now = self.shared.clock.now();
                let arrives = !state.stalled[1 - self.side];
                let queue = &mut state.queues[self.channel][self.side];
                match queue.front().filter(|_| arrives) {
                    Some((due, _)) if *due <= now => {
                        return Ok(queue.pop_front().map(|(_, frame)| frame));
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

    async fn under_way(&self) -> u64 {
        let state = self.shared.lock();
        let (now, is_stalled) = (self.shared.clock.now(), state.stalled[self.side]);
        let frames = state.queues[self.channel][1 - self.side].iter();
        let under_way = frames.filter(|(due, _)| is_stalled || *due > now);
        under_way.map(|(_, frame)| frame.len() as u64).sum()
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

    fn files(&self) -> Option<Arc<dyn Transport>> {
        let files = self.files.clone()?;
        Some(files)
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
    async fn what_a_link_that_stalls_has_arrives_afterwards() {
        let (a, b, link, _) = pair();
        link.stall(0, true);
        assert!(link.is_stalled());
        a.send(vec![1]).await.unwrap();
        a.send(vec![2]).await.unwrap();
        assert_eq!(b.recv().now_or_never(), None);
        // The other direction goes on.
        b.send(vec![3]).await.unwrap();
        assert_eq!(a.recv().await.unwrap(), Some(vec![3]));
        let receiver = tokio::spawn(async move { [b.recv().await.unwrap(), b.recv().await.unwrap()] });
        tokio::task::yield_now().await;
        link.stall(0, false);
        assert!(!link.is_stalled());
        assert_eq!(receiver.await.unwrap(), [Some(vec![1]), Some(vec![2])]);
    }

    #[tokio::test]
    async fn delay_runs_on_the_clock() {
        let (a, b, link, clock) = pair();
        link.set_conditions(LinkConditions {
            delay: Duration::from_millis(300),
            ..LinkConditions::default()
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
                loss: 0.5,
                ..LinkConditions::default()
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
            ..LinkConditions::default()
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
    async fn what_waits_on_the_channel_for_files_holds_up_nothing() {
        let (a, b, link, clock) = pair();
        let (a_files, b_files) = (a.files().unwrap(), b.files().unwrap());
        assert!(a_files.files().is_none());
        a_files.send(b"file".to_vec()).await.unwrap();
        a.send(b"message".to_vec()).await.unwrap();
        assert_eq!(b.recv().await.unwrap(), Some(b"message".to_vec()));
        assert_eq!(link.in_flight(), 1);
        assert!(b.recv().now_or_never().is_none());
        assert_eq!(b_files.recv().await.unwrap(), Some(b"file".to_vec()));

        // The conditions are those of the link.
        link.set_conditions(LinkConditions {
            delay: Duration::from_secs(1),
            ..LinkConditions::default()
        });
        b_files.send(b"back".to_vec()).await.unwrap();
        assert!(a_files.recv().now_or_never().is_none());
        clock.advance(Duration::from_secs(1));
        assert_eq!(a_files.recv().await.unwrap(), Some(b"back".to_vec()));
        assert_eq!((link.stats(0).sent, link.stats(1).sent), (2, 1));
    }

    #[tokio::test]
    async fn files_take_their_time_on_a_slow_link() {
        let (a, b, link, clock) = pair();
        let (a_files, b_files) = (a.files().unwrap(), b.files().unwrap());
        link.set_conditions(LinkConditions {
            delay: Duration::from_secs(1),
            speed: Some(10),
            ..LinkConditions::default()
        });
        for n in 0..3 {
            a_files.send(vec![n; 20]).await.unwrap();
        }
        a.send(vec![9; 1000]).await.unwrap();
        assert_eq!((a_files.under_way().await, b_files.under_way().await), (60, 0));

        clock.advance(Duration::from_secs(1));
        assert_eq!(b.recv().await.unwrap(), Some(vec![9; 1000]), "messages take none");
        assert!(b_files.recv().now_or_never().is_none());
        clock.advance(Duration::from_secs(2));
        assert_eq!(
            a_files.under_way().await,
            40,
            "it arrived, whether or not somebody looked"
        );
        assert_eq!(b_files.recv().await.unwrap(), Some(vec![0; 20]));
        assert!(b_files.recv().now_or_never().is_none());

        // Nothing arrives while the network is gone.
        link.stall(0, true);
        clock.advance(Duration::from_secs(4));
        assert_eq!(a_files.under_way().await, 40);
        link.stall(0, false);
        assert_eq!(a_files.under_way().await, 0);

        // The channel has been free since, and the next frame takes its time.
        a_files.send(vec![3; 20]).await.unwrap();
        clock.advance(Duration::from_millis(2999));
        assert_eq!(a_files.under_way().await, 20);
        clock.advance(Duration::from_millis(1));
        assert_eq!(a_files.under_way().await, 0);

        // What waits goes on at another speed, and in the same order.
        for n in 4..7 {
            a_files.send(vec![n; 20]).await.unwrap();
        }
        link.set_conditions(LinkConditions {
            speed: Some(20),
            ..link.conditions()
        });
        clock.advance(Duration::from_secs(2));
        assert_eq!(a_files.under_way().await, 40);
        link.set_conditions(LinkConditions::default());
        assert_eq!(a_files.under_way().await, 0);
        for n in 1..7 {
            assert_eq!(b_files.recv().await.unwrap(), Some(vec![n; 20]));
        }
    }

    #[tokio::test]
    async fn the_two_channels_close_together() {
        let (a, b, _, _) = pair();
        let files = a.files().unwrap();
        files.send(vec![1]).await.unwrap();
        files.close().await;
        assert!(!a.is_open() && !b.is_open());
        assert_eq!(b.recv().await.unwrap(), None);
        assert_eq!(b.files().unwrap().recv().await.unwrap(), None);
    }

    #[tokio::test]
    #[should_panic(expected = "wait on the channel for files")]
    async fn no_more_than_the_window_waits_on_the_channel_for_files() {
        let (a, _b, _, _) = pair();
        let files = a.files().unwrap();
        for _ in 0..=FILE_WINDOW {
            files.send(vec![0]).await.unwrap();
        }
    }

    #[tokio::test]
    async fn reports_the_connection_kind() {
        let (a, b, link, _) = pair();
        assert_eq!(a.connection_kind(), ConnectionKind::Direct);
        link.set_connection_kind(ConnectionKind::Relayed);
        assert_eq!(b.connection_kind(), ConnectionKind::Relayed);
    }
}
