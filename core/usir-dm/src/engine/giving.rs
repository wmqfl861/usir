// SPDX-License-Identifier: AGPL-3.0-only

//! Sends the files that the peer's phone asks for, on the channel for files.
//!
//! What it asks for goes in pieces, the file first of which the least is
//! left: a picture does not wait for a video that is on its way. Only so many
//! pieces are out that the peer has not taken yet, or the messages on the
//! other channel would wait for them ([`FILE_WINDOW`]).
//!
//! A channel takes many pieces at once, and on a bad line they are on their way
//! for a long time. What counts for the app, and for how long a file takes, is
//! what has arrived. So it gets only a few while it is slow, or may be: what
//! comes next waits for them, and they go for nothing when nobody wants the
//! file any more.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc;
use futures::future::{BoxFuture, Fuse, FusedFuture};
use futures::stream::StreamExt;
use futures::{FutureExt, select_biased};
use usir_types::archive::{FileReader, codes};
use usir_types::transport::FILE_WINDOW;
use usir_types::{Clock, ConversationId, MessageId, Result, Transport, UsirError};

use super::moving::{Mover, Moving, Transfer};
use super::pace::{ENOUGH, LOOK_EVERY, Pace, time_for};
use super::slow::{Slow, Way};
use super::taking::News;
use crate::frame::{self, Body, FileChunk, FilePart, FileStop};

/// How many bytes of a file one frame has. The larger they are, the longer a
/// message waits for the one that is just going.
const PIECE: usize = 16 << 10;
/// How many are read at once: as many as the archive has in one block.
pub(super) const READ_AT_ONCE: usize = 64 << 10;
/// How many files one side asks for at the same time.
pub(super) const AT_ONCE: usize = 16;
/// A file takes long that the peer's phone will not have for so long yet.
const LONG: Duration = Duration::from_secs(20);
/// How often it looks at a new channel: a good one waits for more by then.
const AT_FIRST: Duration = Duration::from_millis(100);

/// One of the files of a message.
pub(super) type Which = (MessageId, FilePart);

/// What the engine says.
pub(super) enum Order {
    /// The peer asks for a file, from this byte on.
    Send(Which, Arc<dyn FileReader>, u64),
    /// It does not want the file any more, or is not to have it.
    Stop(Which),
    /// The peer has taken so many frames since the channel is up.
    Taken(u64),
}

/// What gives the files of a chat on one channel.
pub(super) struct Giver {
    pub chat: ConversationId,
    /// The channel beside the one for files.
    pub messages: Arc<dyn Transport>,
    pub clock: Arc<dyn Clock>,
    /// Hears which files take long.
    pub news: mpsc::UnboundedSender<News>,
    /// Counts how much has arrived.
    pub moving: Moving,
}

/// A file on its way.
struct Leaving {
    reader: Arc<dyn FileReader>,
    /// Where the next piece begins.
    at: u64,
    /// What is read of it from there on.
    read: Vec<u8>,
    /// Its pieces that have not arrived yet: how many bytes will have gone on
    /// the channel with each, and where each ends in the file.
    under_way: VecDeque<(u64, u64)>,
    /// Hears how far it is, unless it is the small version of an image.
    mover: Option<Mover>,
    /// The engine has heard that it takes long.
    is_told: bool,
}

/// The files of one channel.
struct Files {
    giver: Giver,
    /// Those of which something is still to go.
    leaving: BTreeMap<Which, Leaving>,
    /// Those of which the last piece has gone, and not arrived yet.
    arriving: BTreeMap<Which, Leaving>,
    /// How many bytes the channel has been given, and how many of them it took.
    given: u64,
    went: u64,
    /// How fast they arrive.
    pace: Pace,
    /// Too little has arrived so far to say anything about the channel.
    is_new: bool,
    /// The channel is slow, or was when anybody could tell, or may be.
    is_slow: bool,
    /// It has enough to do for now.
    has_enough: bool,
}

impl Leaving {
    fn left(&self) -> u64 {
        self.reader.size().saturating_sub(self.at)
    }

    /// So many bytes have arrived of what went on the channel.
    fn has_arrived(&mut self, bytes: u64) {
        let mut done = None;
        while let Some((_, end)) = self.under_way.pop_front_if(|(with_it, _)| *with_it <= bytes) {
            done = Some(end);
        }
        if let (Some(mover), Some(done)) = (&self.mover, done) {
            mover.has_done(done);
        }
    }

    /// The next piece, and where it begins.
    async fn next_piece(&mut self) -> Result<(u64, Vec<u8>)> {
        if self.read.is_empty() {
            self.read = self.reader.read_at(self.at, READ_AT_ONCE).await?;
        }
        if self.read.is_empty() {
            return Err(UsirError::internal("a file ends before its end"));
        }
        let rest = self.read.split_off(PIECE.min(self.read.len()));
        let piece = std::mem::replace(&mut self.read, rest);
        let at = self.at;
        self.at += piece.len() as u64;
        Ok((at, piece))
    }
}

impl Giver {
    /// Sends what `orders` asks for on `files`, until the channel closes or
    /// nobody gives orders any more.
    pub async fn run(self, files: Arc<dyn Transport>, mut orders: mpsc::UnboundedReceiver<Order>) {
        let clock = self.clock.clone();
        let mut all = Files {
            giver: self,
            leaving: BTreeMap::new(),
            arriving: BTreeMap::new(),
            given: 0,
            went: 0,
            pace: Pace::default(),
            is_new: true,
            is_slow: true,
            has_enough: false,
        };
        let (mut sent, mut taken) = (0, 0);
        // One that has begun goes to its end: both sides count them.
        let mut frame: Fuse<BoxFuture<'_, Result<()>>> = Fuse::terminated();
        let mut look: Fuse<BoxFuture<'_, ()>> = Fuse::terminated();
        loop {
            if frame.is_terminated()
                && sent - taken < FILE_WINDOW as u64
                && !all.has_enough
                && let Some(piece) = all.next_piece().await
            {
                sent += 1;
                frame = files.send(piece).fuse();
            }
            if look.is_terminated() && all.is_at_work() {
                look = clock.sleep(if all.is_new { AT_FIRST } else { LOOK_EVERY }).fuse();
            }
            select_biased! {
                order = orders.next() => match order {
                    Some(Order::Send(which, reader, at)) => all.begin(which, reader, at),
                    Some(Order::Stop(which)) => all.stop(&which),
                    Some(Order::Taken(frames)) => taken = frames.min(sent),
                    None => return,
                },
                result = frame => match result {
                    Ok(()) => all.went = all.given,
                    Err(_) => return,
                },
                () = look => {}
            }
            all.look(files.under_way().await);
        }
    }

    fn begin(&self, (message, part): &Which, reader: Arc<dyn FileReader>, at: u64) -> Leaving {
        let begins = || {
            let transfer = Transfer {
                done: at,
                total: reader.size(),
                leaves: true,
            };
            self.moving.begin((self.chat.clone(), message.clone()), transfer)
        };
        let mover = (*part == FilePart::Whole).then(begins);
        Leaving {
            reader,
            at,
            read: Vec::new(),
            under_way: VecDeque::new(),
            mover,
            is_told: false,
        }
    }
}

impl Files {
    /// The peer asks for a file.
    fn begin(&mut self, which: Which, reader: Arc<dyn FileReader>, at: u64) {
        // Nobody who keeps to the protocol asks for more.
        if self.leaving.len() < AT_ONCE {
            self.stop(&which);
            let file = self.giver.begin(&which, reader, at);
            self.leaving.insert(which, file);
        }
    }

    /// Nothing more of a file goes.
    fn stop(&mut self, which: &Which) {
        self.leaving.remove(which);
        self.arriving.remove(which);
    }

    /// Whether something is on its way, or is to go.
    fn is_at_work(&self) -> bool {
        !(self.leaving.is_empty() && self.arriving.is_empty())
    }

    /// The frame with the next piece of the file of which the least is left.
    /// The peer hears of one that cannot be read.
    async fn next_piece(&mut self) -> Option<Vec<u8>> {
        loop {
            let (which, file) = self.leaving.iter_mut().min_by_key(|(_, file)| file.left())?;
            let which = which.clone();
            let piece = file.next_piece().await;
            let (message_id, part) = (which.0.to_string(), which.1.into());
            match piece {
                Ok((offset, data)) => {
                    let end = offset + data.len() as u64;
                    let frame = frame::encode(Body::FileChunk(FileChunk {
                        message_id,
                        part,
                        offset,
                        data,
                    }));
                    self.given += frame.len() as u64;
                    file.under_way.push_back((self.given, end));
                    if file.left() == 0
                        && let Some(file) = self.leaving.remove(&which)
                    {
                        self.arriving.insert(which, file);
                    }
                    return Some(frame);
                }
                Err(error) => {
                    self.leaving.remove(&which);
                    let gone = error.code == codes::FILE_DAMAGED;
                    let stop = FileStop { message_id, part, gone };
                    // When this fails the other channel is closed as well.
                    let _ = self.giver.messages.send(frame::encode(Body::FileStop(stop))).await;
                }
            }
        }
    }

    /// Sees how far the files are while so many bytes of what the channel took
    /// are `under_way`.
    fn look(&mut self, under_way: u64) {
        let arrived = self.went.saturating_sub(under_way);
        for file in self.leaving.values_mut().chain(self.arriving.values_mut()) {
            file.has_arrived(arrived);
        }
        self.arriving.retain(|_, file| !file.under_way.is_empty());
        if self.is_at_work() {
            self.pace.saw(self.giver.clock.uptime(), arrived);
            self.see_which_take_long(arrived);
        } else {
            self.pace.rest();
        }
        self.is_slow = match self.pace.rate() {
            Some(_) => self.pace.slow().is_some(),
            None if self.is_new => arrived < ENOUGH,
            None => self.is_slow,
        };
        self.is_new &= arrived < ENOUGH;
        self.has_enough = under_way >= ENOUGH && self.is_slow;
    }

    /// Tells the engine which files the peer's phone will not have for long,
    /// each once. So many bytes have arrived.
    fn see_which_take_long(&mut self, arrived: u64) {
        let Some(pace) = self.pace.slow() else {
            return;
        };
        let to_come = |bytes: u64| bytes.saturating_sub(arrived);
        // Those go first, and then the others in this order.
        let arriving = self.arriving.iter_mut().map(|(which, file)| {
            let last = file.under_way.back().map_or(0, |(with_it, _)| to_come(*with_it));
            (which, file, last)
        });
        let mut leaving: Vec<_> = self.leaving.iter_mut().collect();
        leaving.sort_by_key(|(_, file)| file.left());
        let mut before = to_come(self.given);
        let leaving = leaving.into_iter().map(|(which, file)| {
            before += file.left();
            (which, file, before)
        });
        for ((message, part), file, to_come) in arriving.chain(leaving) {
            if *part == FilePart::Small || file.is_told || time_for(to_come, pace) < LONG {
                continue;
            }
            file.is_told = true;
            let slow = Slow {
                chat: self.giver.chat.clone(),
                message: message.clone(),
                rate: pace,
                way: Way::Leaves,
            };
            // Nobody listens any more when the engine ends.
            let _ = self.giver.news.unbounded_send(News::Slow(slow));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::pin::pin;

    use async_trait::async_trait;
    use futures::executor::block_on;
    use usir_testkit::clock::ManualClock;
    use usir_testkit::platform::SeededRng;
    use usir_testkit::transport::{LinkConditions, LoopbackLink, loopback_pair};

    /// A file of so many bytes.
    struct Blank(u64);

    #[async_trait]
    impl FileReader for Blank {
        fn size(&self) -> u64 {
            self.0
        }

        async fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
            let rest = usize::try_from(self.0.saturating_sub(offset)).unwrap();
            Ok(vec![0; rest.min(len)])
        }
    }

    /// Gives the files of these messages that the peer asks for at once, on a
    /// channel on which so many bytes arrive in a second. Says what the engine
    /// hears in the first `tenths` of a second, and how many bytes are on
    /// their way by then.
    fn gives(asked: &[(&str, FilePart, u64)], speed: u64, tenths: u32) -> (Vec<Slow>, u64) {
        let clock = ManualClock::default();
        let phone: Arc<dyn Clock> = Arc::new(clock.clone());
        let (ours, _theirs, link): (_, _, LoopbackLink) = loopback_pair(phone.clone(), Arc::new(SeededRng::new(1)));
        link.set_conditions(LinkConditions {
            speed: Some(speed),
            ..link.conditions()
        });
        let (news, mut heard) = mpsc::unbounded();
        let files = ours.files().expect("a channel for files");
        let giver = Giver {
            chat: ConversationId::new("dm/!1:s"),
            messages: Arc::new(ours),
            clock: phone,
            news,
            moving: Moving::default(),
        };
        let (orders, hears) = mpsc::unbounded();
        for (message, part, size) in asked {
            let which = (MessageId::new(*message), *part);
            orders
                .unbounded_send(Order::Send(which, Arc::new(Blank(*size)), 0))
                .unwrap();
        }
        let mut gives = pin!(giver.run(files.clone(), hears));
        for _ in 0..tenths {
            assert!(gives.as_mut().now_or_never().is_none());
            clock.advance(Duration::from_millis(100));
        }
        let told = std::iter::from_fn(|| match heard.try_recv().ok()? {
            News::Slow(slow) => Some(slow),
            News::Settled(..) => panic!("nothing comes"),
        });
        (told.collect(), block_on(files.under_way()))
    }

    #[test]
    fn the_engine_hears_once_of_each_file_that_takes_long() {
        // The second is there after nine seconds. Nobody asks how long the
        // small version of an image takes.
        let asked = [
            ("one", FilePart::Small, 200_000),
            ("two", FilePart::Whole, 90_000),
            ("three", FilePart::Whole, 400_000),
            ("four", FilePart::Whole, 300_000),
        ];
        let (told, _) = gives(&asked, 10_000, 600);
        let told = told.iter().map(|slow| (slow.message.as_str(), slow.way));
        assert_eq!(
            told.collect::<Vec<_>>(),
            [("four", Way::Leaves), ("three", Way::Leaves)]
        );
    }

    #[test]
    fn only_a_channel_that_is_not_slow_gets_all_that_it_takes() {
        let large = [("one", FilePart::Whole, 5_000_000)];
        for tenths in [1, 30, 300] {
            let (_, on_their_way) = gives(&large, 20_000, tenths);
            let is_enough = on_their_way.abs_diff(ENOUGH) <= PIECE as u64;
            assert!(is_enough, "{on_their_way} bytes after {tenths}");
        }
        let (told, on_their_way) = gives(&large, 1_000_000, 4);
        assert!(told.is_empty() && on_their_way > 1_500_000, "{on_their_way} bytes");
    }
}
