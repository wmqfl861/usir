// SPDX-License-Identifier: AGPL-3.0-only

//! How fast the files go on a way: over a channel, or from the server.
//!
//! On a line that loses packets a channel can be many times slower than the
//! way through the servers. It sends half as much after each packet that gets
//! lost, and the longer the way, the longer it takes until it sends more
//! again. Each side sees that by what arrives.
//!
//! The other way is of no use where the line is narrow: then both are as slow,
//! and take from each other. So a channel that carries as much as such a line
//! often has does not count as slow, and [`slow`](super::slow) tries whether
//! the other way helps.

use std::collections::VecDeque;
use std::time::Duration;

/// How often somebody looks at how far a file is.
pub(super) const LOOK_EVERY: Duration = Duration::from_secs(1);
/// What counts is what arrived in so long a time, the last one.
pub(super) const WINDOW: Duration = Duration::from_secs(10);
/// Nobody can tell before that.
const AT_LEAST: Duration = Duration::from_secs(5);
/// Looks that come within so long are as good as one.
const AT_ONCE: Duration = Duration::from_millis(200);
/// When nobody has looked for so long, the phone slept.
pub(super) const SLEPT: Duration = Duration::from_secs(3);
/// A channel is slow on which fewer bytes than this arrive in a second.
const SLOW: u64 = 64 << 10;
/// Only so many bytes are on their way on a slow channel. In a second it is
/// enough for one that is not slow any more.
pub(super) const ENOUGH: u64 = 3 * SLOW;

/// What has arrived on a way, and when.
#[derive(Debug, Default)]
pub(super) struct Pace {
    /// How long the phone had been running, and how many bytes had arrived by
    /// then all in all.
    seen: VecDeque<(Duration, u64)>,
}

impl Pace {
    /// So many bytes have arrived by `now`, all in all.
    pub fn saw(&mut self, now: Duration, bytes: u64) {
        let since = |at: Duration| now.saturating_sub(at);
        if self.seen.back().is_some_and(|(last, _)| since(*last) > SLEPT) {
            self.seen.clear();
        }
        let bytes = self.seen.back().map_or(bytes, |(_, before)| bytes.max(*before));
        let before_last = self.seen.len().checked_sub(2).and_then(|place| self.seen.get(place));
        if before_last.is_some_and(|(at, _)| since(*at) < AT_ONCE) {
            self.seen.pop_back();
        }
        self.seen.push_back((now, bytes));
        while self.seen.get(1).is_some_and(|(at, _)| since(*at) >= WINDOW) {
            self.seen.pop_front();
        }
    }

    /// Nothing is on its way now: what comes later says nothing about before.
    pub fn rest(&mut self) {
        self.seen.clear();
    }

    /// How many bytes arrive in a second; `None` while nobody can tell.
    pub fn rate(&self) -> Option<u64> {
        let (from, before) = self.seen.front()?;
        let (until, all) = self.seen.back()?;
        let time = until.saturating_sub(*from);
        (time >= AT_LEAST).then(|| in_a_second(all.saturating_sub(*before), time))
    }

    /// The same, when it is so little that the channel is slow.
    pub fn slow(&self) -> Option<u64> {
        self.rate().filter(|rate| *rate < SLOW)
    }
}

fn in_a_second(bytes: u64, time: Duration) -> u64 {
    let rate = u128::from(bytes) * 1000 / time.as_millis().max(1);
    u64::try_from(rate).unwrap_or(u64::MAX)
}

/// How long `bytes` take on a way on which so many arrive in a second.
pub(super) fn time_for(bytes: u64, rate: u64) -> Duration {
    Duration::from_millis(bytes.saturating_mul(1000) / rate.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    /// What a side sees that looks each second while so many bytes arrive in
    /// each of `seconds`.
    fn after(pace: &mut Pace, seconds: impl IntoIterator<Item = u64>) {
        let (mut now, mut all) = pace.seen.back().copied().unwrap_or((SECOND, 0));
        pace.saw(now, all);
        for bytes in seconds {
            (now, all) = (now + SECOND, all + bytes);
            pace.saw(now, all);
        }
    }

    #[test]
    fn what_arrived_in_the_last_ten_seconds_counts() {
        let mut pace = Pace::default();
        assert_eq!(pace.rate(), None);
        after(&mut pace, [10_000; 4]);
        assert_eq!(pace.rate(), None, "it is too early to tell");
        after(&mut pace, [10_000]);
        assert_eq!(pace.rate(), Some(10_000));
        after(&mut pace, [20_000; 10]);
        assert_eq!(pace.rate(), Some(20_000));
        after(&mut pace, [0; 9]);
        assert_eq!(pace.rate(), Some(2_000));
        after(&mut pace, [0]);
        assert_eq!(pace.rate(), Some(0));
    }

    #[test]
    fn a_channel_that_carries_enough_is_not_slow() {
        for (bytes, slow) in [(SLOW, None), (SLOW - 1, Some(SLOW - 1))] {
            let mut pace = Pace::default();
            after(&mut pace, [bytes; 7]);
            assert_eq!((pace.rate(), pace.slow()), (Some(bytes), slow));
        }
    }

    #[test]
    fn what_happened_before_a_rest_or_a_sleep_does_not_count() {
        for slept in [false, true] {
            let mut pace = Pace::default();
            after(&mut pace, [100; 8]);
            assert_eq!(pace.rate(), Some(100));
            if slept {
                let (now, all) = pace.seen.back().copied().unwrap();
                pace.saw(now + SLEPT + SECOND, all);
            } else {
                pace.rest();
            }
            after(&mut pace, [7; 4]);
            assert_eq!(pace.rate(), None);
            after(&mut pace, [7]);
            assert_eq!(pace.rate(), Some(7));
        }
    }

    #[test]
    fn somebody_who_looks_all_the_time_sees_the_same() {
        let (mut pace, each) = (Pace::default(), Duration::from_millis(3));
        for look in 0..10_000 {
            pace.saw(SECOND + look * each, u64::from(look) * 30);
        }
        // The first look of the last ten seconds can be a little older.
        assert!(pace.rate().unwrap().abs_diff(10_000) < 10, "{:?}", pace.rate());
        assert!(pace.seen.len() < 110, "{} looks are kept", pace.seen.len());
    }

    #[test]
    fn a_file_takes_so_long() {
        assert_eq!(time_for(1_500, 1_000), Duration::from_millis(1_500));
        assert_eq!(time_for(5, 0), 5 * SECOND);
        assert_eq!(time_for(0, 0), Duration::ZERO);
        assert!(time_for(u64::MAX, 1) > 10_000_000 * SECOND);
    }
}
