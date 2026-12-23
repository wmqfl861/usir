// SPDX-License-Identifier: AGPL-3.0-only

//! One end of the channel between the two phones, with the rules on time and
//! on stopping (docs/protocol/wp4-migration.md, section 6).
//!
//! What a phone sends waits in a short queue that a task of its own empties:
//! whoever stops waiting to send does not cut a frame in half, which would
//! end the channel, and the other phone hears that this one is still here
//! while it is busy with the archive.

use std::sync::Arc;
use std::time::Duration;

use futures::SinkExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::{Either, select};
use futures::lock::Mutex as AsyncMutex;
use futures::stream::StreamExt as _;
use usir_types::clock::timeout;
use usir_types::{Clock, Transport, UsirError};

use super::frame::{Frame, StopReason};

/// How long a phone sends nothing before it says that it is still here.
const ALIVE_EVERY: Duration = Duration::from_secs(5);
/// How long it waits for the other one to send anything.
const SILENCE: Duration = Duration::from_secs(30);
/// How long one frame may take to go out, while the other phone is busy.
const SEND_LIMIT: Duration = Duration::from_secs(120);
/// How many frames wait to be sent, besides the one that is.
const QUEUE: usize = 1;

/// Why it ended before everything was over.
#[derive(Debug)]
pub(super) enum Ended {
    /// The other phone stopped it.
    Stopped(StopReason),
    /// The channel is gone, or the other phone is silent.
    Lost,
    /// The other phone sent what has no place here.
    Wrong(&'static str),
    /// This phone stops it, and says so to the other one.
    Here {
        /// What it says.
        tell: StopReason,
        /// What this phone shows.
        error: UsirError,
    },
}

impl From<UsirError> for Ended {
    fn from(error: UsirError) -> Self {
        Self::Here {
            tell: StopReason::Failed,
            error,
        }
    }
}

/// One end of the channel.
pub(super) struct Line {
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    queue: AsyncMutex<mpsc::Sender<Vec<u8>>>,
    /// Done once everything in the queue was sent, or nothing can be.
    sent: oneshot::Receiver<()>,
}

impl Line {
    pub(super) fn new(transport: Arc<dyn Transport>, clock: Arc<dyn Clock>) -> Self {
        let (queue, waiting) = mpsc::channel(QUEUE);
        let (done, sent) = oneshot::channel();
        let sender = send_all(transport.clone(), clock.clone(), waiting);
        tokio::spawn(async move {
            sender.await;
            let _ = done.send(());
        });
        Self {
            transport,
            clock,
            queue: AsyncMutex::new(queue),
            sent,
        }
    }

    /// Sends `frame` once there is room for it in the queue. Stopping to wait
    /// is safe.
    pub(super) async fn send(&self, frame: &Frame) -> Result<(), Ended> {
        let frame = frame
            .encode()
            .ok_or_else(|| UsirError::internal(format!("too long a frame: {frame:?}")))?;
        self.queue.lock().await.send(frame).await.map_err(|_| Ended::Lost)
    }

    /// The next frame that says something new. Stopping to wait is safe.
    pub(super) async fn receive(&self) -> Result<Frame, Ended> {
        loop {
            let frame = match timeout(&*self.clock, SILENCE, self.transport.recv()).await {
                Ok(Ok(Some(frame))) => frame,
                Ok(Ok(None) | Err(_)) | Err(_) => return Err(Ended::Lost),
            };
            match Frame::decode(frame) {
                Some(Frame::Alive) => {}
                Some(Frame::Stop(reason)) => return Err(Ended::Stopped(reason)),
                Some(frame) => return Ok(frame),
                None => return Err(Ended::Wrong("a frame that cannot be read")),
            }
        }
    }

    /// The same, which has to come within `limit`.
    pub(super) async fn receive_within(&self, limit: Duration) -> Result<Frame, Ended> {
        timeout(&*self.clock, limit, self.receive())
            .await
            .unwrap_or(Err(Ended::Lost))
    }

    /// Sends the `last` frame, if there is one, and waits until the other
    /// phone has it: it closes the channel then. After `limit` this one does.
    /// Gives why the other phone had stopped, if it had before it got that
    /// frame.
    pub(super) async fn finish(self, last: Option<Frame>, limit: Duration) -> Option<StopReason> {
        let Self {
            transport,
            clock,
            queue,
            sent,
        } = self;
        let goodbye = async {
            let mut queue = queue.into_inner();
            queue.send(last?.encode()?).await.ok()?;
            drop(queue);
            let _ = sent.await;
            while let Ok(Some(frame)) = transport.recv().await {
                if let Some(Frame::Stop(reason)) = Frame::decode(frame) {
                    return Some(reason);
                }
            }
            None
        };
        let stopped = timeout(&*clock, limit, goodbye).await.unwrap_or_default();
        transport.close().await;
        stopped
    }
}

/// Sends the frames of `waiting` in turn, and something else in between when
/// there are none for a while. Ends with the last of them, or once the channel
/// is gone.
async fn send_all(transport: Arc<dyn Transport>, clock: Arc<dyn Clock>, mut waiting: mpsc::Receiver<Vec<u8>>) {
    let alive = Frame::Alive.encode().expect("a short frame");
    loop {
        let frame = match select(waiting.next(), clock.sleep(ALIVE_EVERY)).await {
            Either::Left((Some(frame), _)) => frame,
            Either::Left((None, _)) => return,
            Either::Right(((), _)) => alive.clone(),
        };
        match timeout(&*clock, SEND_LIMIT, transport.send(frame)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return,
            Err(_) => return transport.close().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;

    use async_trait::async_trait;
    use futures::future::join;
    use futures::poll;
    use tokio::sync::Semaphore;
    use usir_testkit::block_on;
    use usir_testkit::clock::ManualClock;
    use usir_testkit::platform::SeededRng;
    use usir_testkit::transport::{LoopbackLink, LoopbackTransport, loopback_pair};
    use usir_types::{ConnectionKind, Result};
    use zeroize::Zeroizing;

    use super::*;

    fn ends() -> (LoopbackTransport, LoopbackTransport, LoopbackLink, ManualClock) {
        let clock = ManualClock::default();
        let (here, there, link) = loopback_pair(Arc::new(clock.clone()), Arc::new(SeededRng::new(1)));
        (here, there, link, clock)
    }

    fn pair() -> (Line, LoopbackTransport, LoopbackLink, ManualClock) {
        let (here, there, link, clock) = ends();
        (Line::new(Arc::new(here), Arc::new(clock.clone())), there, link, clock)
    }

    async fn read(there: &LoopbackTransport) -> Frame {
        Frame::decode(there.recv().await.unwrap().expect("a frame")).expect("one that can be read")
    }

    async fn write(there: &LoopbackTransport, frame: Frame) {
        there.send(frame.encode().unwrap()).await.unwrap();
    }

    fn data(byte: u8) -> Frame {
        Frame::Data(Zeroizing::new(vec![byte]))
    }

    /// Moves the clock on by `seconds` once `count` wait for it.
    async fn pass(clock: &ManualClock, count: usize, seconds: u64) {
        while clock.pending_sleeps() < count {
            tokio::task::yield_now().await;
        }
        clock.advance(Duration::from_secs(seconds));
    }

    #[test]
    fn a_phone_with_nothing_to_send_says_that_it_is_there() {
        block_on(async {
            let (line, there, _, clock) = pair();
            for _ in 0..3 {
                pass(&clock, 1, 5).await;
                assert_eq!(read(&there).await, Frame::Alive);
            }
            line.send(&Frame::Ready).await.unwrap();
            assert_eq!(read(&there).await, Frame::Ready);
        });
    }

    #[test]
    fn a_phone_that_is_silent_for_long_is_lost() {
        block_on(async {
            let (line, there, _, clock) = pair();
            let other = async {
                // The line waits for a frame, and its sender for the next time.
                pass(&clock, 2, 4).await;
                write(&there, Frame::Alive).await;
                write(&there, Frame::Taken(7)).await;
            };
            let (frame, ()) = join(line.receive(), other).await;
            assert_eq!(frame.unwrap(), Frame::Taken(7));
            let (frame, ()) = join(line.receive(), pass(&clock, 2, 30)).await;
            assert!(matches!(frame, Err(Ended::Lost)), "{frame:?}");
        });
    }

    #[test]
    fn a_frame_can_be_wanted_sooner() {
        block_on(async {
            let (line, there, _, clock) = pair();
            let other = async {
                for _ in 0..3 {
                    pass(&clock, 3, 4).await;
                    write(&there, Frame::Alive).await;
                }
            };
            let limit = Duration::from_secs(10);
            let (frame, ()) = join(line.receive_within(limit), other).await;
            assert!(
                matches!(frame, Err(Ended::Lost)),
                "that it is there is not enough: {frame:?}"
            );
        });
    }

    #[test]
    fn the_end_of_the_other_phone_is_told_apart() {
        block_on(async {
            let (line, there, _, _) = pair();
            write(&there, Frame::Stop(StopReason::Cancelled)).await;
            let stopped = line.receive().await;
            assert!(matches!(stopped, Err(Ended::Stopped(StopReason::Cancelled))));
            there.send(vec![200]).await.unwrap();
            let wrong = line.receive().await;
            assert!(matches!(wrong, Err(Ended::Wrong(_))));
            there.close().await;
            assert!(matches!(line.receive().await, Err(Ended::Lost)));
        });
    }

    #[test]
    fn the_last_frame_arrives_after_all_others() {
        block_on(async {
            let (line, there, link, _) = pair();
            let other = async {
                let mut frames = Vec::new();
                for _ in 0..4 {
                    frames.push(read(&there).await);
                }
                there.close().await;
                frames
            };
            let sending = async {
                for byte in 0..3 {
                    line.send(&data(byte)).await.unwrap();
                }
                line.finish(Some(Frame::Stop(StopReason::NotOwn)), Duration::from_secs(2))
                    .await
            };
            let (stopped, frames) = join(sending, other).await;
            assert_eq!(stopped, None);
            let last = Frame::Stop(StopReason::NotOwn);
            assert_eq!(frames, [data(0), data(1), data(2), last]);
            assert!(!link.is_open());
        });
    }

    #[test]
    fn a_phone_waits_for_the_other_one_to_close_only_for_a_while() {
        block_on(async {
            let (line, there, link, clock) = pair();
            let last = Some(Frame::Stop(StopReason::Failed));
            let limit = Duration::from_secs(2);
            let other = async {
                assert_eq!(read(&there).await, Frame::Stop(StopReason::Failed));
                assert!(link.is_open());
                pass(&clock, 1, 2).await;
            };
            let (stopped, ()) = join(line.finish(last, limit), other).await;
            assert_eq!(stopped, None);
            assert!(!link.is_open());
            assert_eq!(there.recv().await.unwrap(), None);
        });
    }

    /// Each phone could wait for the other one to close.
    #[test]
    fn a_phone_that_had_stopped_need_not_close() {
        block_on(async {
            let (line, there, link, _) = pair();
            write(&there, Frame::Taken(1)).await;
            write(&there, Frame::Stop(StopReason::Cancelled)).await;
            let stopped = line.finish(Some(Frame::Ready), Duration::from_secs(2)).await;
            assert_eq!(stopped, Some(StopReason::Cancelled));
            assert!(!link.is_open());
        });
    }

    #[test]
    fn a_channel_that_is_gone_takes_nothing() {
        block_on(async {
            let (line, _, link, _) = pair();
            link.disconnect();
            while line.send(&Frame::Ready).await.is_ok() {
                tokio::task::yield_now().await;
            }
            let stopped = line.finish(Some(Frame::Ready), Duration::from_secs(2)).await;
            assert_eq!(stopped, None);
        });
    }

    /// A channel that sends when the test lets it.
    struct Slow {
        inner: LoopbackTransport,
        link: LoopbackLink,
        frames: Semaphore,
        /// Like the one over TCP: a frame that is given up halfway ends it.
        cuts: bool,
    }

    impl Slow {
        fn new(inner: LoopbackTransport, link: &LoopbackLink, cuts: bool) -> Arc<Self> {
            Arc::new(Self {
                inner,
                link: link.clone(),
                frames: Semaphore::new(0),
                cuts,
            })
        }
    }

    struct CutUnlessDone<'a> {
        link: &'a LoopbackLink,
        done: bool,
    }

    impl Drop for CutUnlessDone<'_> {
        fn drop(&mut self) {
            if !self.done {
                self.link.disconnect();
            }
        }
    }

    #[async_trait]
    impl Transport for Slow {
        async fn send(&self, frame: Vec<u8>) -> Result<()> {
            let mut cut = CutUnlessDone {
                link: &self.link,
                done: !self.cuts,
            };
            self.frames.acquire().await.unwrap().forget();
            let sent = self.inner.send(frame).await;
            cut.done = true;
            sent
        }

        async fn recv(&self) -> Result<Option<Vec<u8>>> {
            self.inner.recv().await
        }

        async fn close(&self) {
            self.inner.close().await;
        }

        fn is_open(&self) -> bool {
            self.inner.is_open()
        }

        fn connection_kind(&self) -> ConnectionKind {
            self.inner.connection_kind()
        }

        fn max_frame_len(&self) -> usize {
            self.inner.max_frame_len()
        }
    }

    /// The other phone takes nothing any more, though the channel is there.
    #[test]
    fn a_frame_that_does_not_go_out_ends_it() {
        block_on(async {
            let (inner, _, link, clock) = ends();
            let (mut queue, waiting) = mpsc::channel(QUEUE);
            let transport = Slow::new(inner, &link, false);
            let mut sender = pin!(send_all(transport, Arc::new(clock.clone()), waiting));
            queue.send(vec![0]).await.unwrap();
            assert!(poll!(sender.as_mut()).is_pending());
            clock.advance(Duration::from_secs(119));
            assert!(poll!(sender.as_mut()).is_pending() && link.is_open());
            clock.advance(Duration::from_secs(1));
            assert!(poll!(sender.as_mut()).is_ready() && !link.is_open());
        });
    }

    #[test]
    fn stopping_to_wait_cuts_no_frame_in_half() {
        block_on(async {
            let (inner, there, link, clock) = ends();
            let transport = Slow::new(inner, &link, true);
            let line = Line::new(transport.clone(), Arc::new(clock.clone()));
            // The one that finds no more room is given up. It may be on its
            // way all the same.
            let mut sent = 0;
            while let Either::Left((done, _)) = select(
                Box::pin(line.send(&data(sent))),
                Box::pin(async {
                    for _ in 0..100 {
                        tokio::task::yield_now().await;
                    }
                }),
            )
            .await
            {
                done.unwrap();
                sent += 1;
            }
            assert!(sent > 0 && link.is_open());
            transport.frames.add_permits(100);
            line.send(&Frame::Ready).await.unwrap();
            let mut arrived = 0;
            loop {
                match read(&there).await {
                    Frame::Ready => break,
                    frame => assert_eq!(frame, data(arrived)),
                }
                arrived += 1;
            }
            assert!(arrived == sent || arrived == sent + 1, "{arrived} of {sent}");
        });
    }
}
