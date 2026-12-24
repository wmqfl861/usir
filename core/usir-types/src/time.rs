// SPDX-License-Identifier: AGPL-3.0-only

//! Points in time.

use std::ops::{Add, Sub};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC. The same unit as Matrix's
/// `origin_server_ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(i64);

impl Timestamp {
    /// 1970-01-01T00:00:00Z.
    pub const UNIX_EPOCH: Self = Self(0);

    /// The last time that has a date in Dart and JavaScript. The first one is
    /// as far from the epoch.
    pub const LAST_DATE: Self = Self(8_640_000_000_000_000);

    /// The time `millis` milliseconds after the Unix epoch.
    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// Milliseconds after the Unix epoch.
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// The time `millis` that a server gives for something. It can say any
    /// number, also one without a date, which no page could show. What is
    /// before 1970 becomes the epoch, and what is after
    /// [`Self::LAST_DATE`] becomes that.
    pub fn said_by_server(millis: i64) -> Self {
        Self(millis).clamp(Self::UNIX_EPOCH, Self::LAST_DATE)
    }

    /// Whether it has a date, see [`Self::LAST_DATE`].
    pub const fn has_date(self) -> bool {
        -Self::LAST_DATE.0 <= self.0 && self.0 <= Self::LAST_DATE.0
    }

    /// This time plus `duration`, saturating at the largest timestamp.
    pub fn saturating_add(self, duration: Duration) -> Self {
        Self(self.0.saturating_add(duration_millis(duration)))
    }

    /// This time minus `duration`, saturating at the smallest timestamp.
    pub fn saturating_sub(self, duration: Duration) -> Self {
        Self(self.0.saturating_sub(duration_millis(duration)))
    }

    /// The time from `earlier` to this time, or zero if `earlier` is later.
    pub fn saturating_duration_since(self, earlier: Self) -> Duration {
        self.checked_duration_since(earlier).unwrap_or(Duration::ZERO)
    }

    /// The time from `earlier` to this time, or `None` if `earlier` is later.
    pub fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        let millis = self.0.checked_sub(earlier.0)?;
        u64::try_from(millis).ok().map(Duration::from_millis)
    }
}

impl Add<Duration> for Timestamp {
    type Output = Self;

    fn add(self, duration: Duration) -> Self {
        self.saturating_add(duration)
    }
}

impl Sub<Duration> for Timestamp {
    type Output = Self;

    fn sub(self, duration: Duration) -> Self {
        self.saturating_sub(duration)
    }
}

fn duration_millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_saturates() {
        let t = Timestamp::from_millis(1_000);
        assert_eq!((t + Duration::from_millis(500)).as_millis(), 1_500);
        assert_eq!((t - Duration::from_secs(2)).as_millis(), -1_000);
        assert_eq!(
            Timestamp::from_millis(i64::MAX) + Duration::MAX,
            Timestamp::from_millis(i64::MAX)
        );
    }

    /// JSON goes up to 2^53, which is later than the last date.
    #[test]
    fn whatever_a_server_says_has_a_date() {
        let (last, most) = (Timestamp::LAST_DATE.as_millis(), (1 << 53) - 1);
        let said = [i64::MIN, -most, -1, 0, 1, last, last + 1, most, i64::MAX];
        let times = said.map(|millis| Timestamp::said_by_server(millis).as_millis());
        assert_eq!(times, [0, 0, 0, 0, 1, last, last, last, last]);

        let has_date = |millis| Timestamp::from_millis(millis).has_date();
        assert!([-last, -1, 0, last].into_iter().all(has_date));
        assert!(![i64::MIN, -last - 1, last + 1, most].into_iter().any(has_date));
    }

    #[test]
    fn durations_between_times() {
        let a = Timestamp::from_millis(1_000);
        let b = Timestamp::from_millis(3_500);
        assert_eq!(b.saturating_duration_since(a), Duration::from_millis(2_500));
        assert_eq!(a.saturating_duration_since(b), Duration::ZERO);
        assert_eq!(a.checked_duration_since(b), None);
    }
}
