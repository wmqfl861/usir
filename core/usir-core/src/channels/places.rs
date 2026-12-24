// SPDX-License-Identifier: AGPL-3.0-only

//! Which places the messages of a channel get in its timeline.
//!
//! The order is that of the account's own server, and places are in
//! milliseconds: the time at which the sender's server took the message, as
//! far as that fits into the order. Any server can say any time, so a wrong
//! one must neither turn the order round nor take the room from the others.

/// How much room there is at least between a message and a gap after it, for
/// what is missing there.
const ROOM: i64 = 10_000;

/// Where messages from `times`, the oldest first, go after everything else,
/// of which the last is at `last`. Nothing is later than `now`, except where
/// the order takes that.
pub(super) fn after(last: Option<i64>, times: impl IntoIterator<Item = i64>, now: i64) -> Vec<i64> {
    let mut last = last;
    let place = |time: i64| {
        let time = time.min(now);
        let place = last.map_or(time, |last| time.max(last.saturating_add(1)));
        last = Some(place);
        place
    };
    times.into_iter().map(place).collect()
}

/// Where a gap goes after the message at `last` and before the next one, which
/// is from `time`.
pub(super) fn gap_after(last: Option<i64>, time: i64, now: i64) -> i64 {
    let before_next = time.min(now).saturating_sub(1);
    last.map_or(before_next, |last| before_next.max(last.saturating_add(ROOM)))
}

/// Where messages from `times`, the oldest first, go right before `next` and
/// after `last`, if there is something before them.
///
/// Those that do not fit any more because there is no room left get the same
/// place as the one after them.
pub(super) fn before(next: i64, last: Option<i64>, times: &[i64]) -> Vec<i64> {
    // A time near the last message, or before it, says nothing: with such a
    // one the others would not have any room.
    let kept_free = last.map(|last| last.saturating_add((next.saturating_sub(last) / 2).min(ROOM)));
    let mut next = next;
    let mut places: Vec<i64> = times
        .iter()
        .rev()
        .map(|time| {
            let highest = next.saturating_sub(1);
            let place = match kept_free {
                Some(kept_free) if *time <= kept_free => highest,
                _ => highest.min(*time),
            };
            next = last.map_or(place, |last| place.max(last.saturating_add(1)));
            next
        })
        .collect();
    places.reverse();
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    fn is_ordered(places: &[i64]) -> bool {
        places.is_sorted_by(|a, b| a < b)
    }

    #[test]
    fn what_comes_later_goes_after_the_rest() {
        assert_eq!(after(None, [5, 7], NOW), [5, 7]);
        assert_eq!(after(Some(3), [5, 7], NOW), [5, 7]);
        // Two at the same time, one from before, one from the future.
        let places = after(Some(5), [5, 5, 2, NOW + 99, 9], NOW);
        assert_eq!(places, [6, 7, 8, NOW, NOW + 1]);
        assert_eq!(after(Some(NOW + 4), [NOW], NOW), [NOW + 5]);
        assert_eq!(after(None, [], NOW), [0; 0]);
        assert_eq!(after(Some(i64::MAX), [1], NOW), [i64::MAX]);
    }

    #[test]
    fn a_gap_leaves_room_for_what_is_missing() {
        // At the edge there is all the room in front of it.
        assert_eq!(gap_after(None, 500, NOW), 499);
        assert_eq!(gap_after(None, NOW + 7, NOW), NOW - 1);
        assert_eq!(gap_after(Some(100), 500_000, NOW), 499_999);
        assert_eq!(gap_after(Some(100), 101, NOW), 100 + ROOM);
        assert_eq!(gap_after(Some(NOW), 101, NOW), NOW + ROOM);
    }

    #[test]
    fn what_was_missing_goes_where_it_was() {
        assert_eq!(before(900, None, &[100, 200, 300]), [100, 200, 300]);
        assert_eq!(before(900, Some(50), &[500, 600, 700]), [500, 600, 700]);
        // Later than the next one; earlier than the last one; like the others.
        assert_eq!(before(90_000, Some(50), &[70_000, 95_000]), [70_000, 89_999]);
        assert_eq!(before(90_000, Some(50), &[70_000, 7, 80_000]), [70_000, 79_999, 80_000]);
        assert_eq!(before(90_000, Some(50), &[70_000; 3]), [69_998, 69_999, 70_000]);
        assert_eq!(before(90_000, Some(50), &[]), [0; 0]);
        // At the edge a wrong time moves everything before it, in order.
        assert_eq!(before(900, None, &[100, 0, 300]), [-1, 0, 300]);
    }

    /// Whatever the servers say, the order is right as long as there is room.
    #[test]
    fn wrong_times_leave_room_for_the_others() {
        let (last, next) = (1_000, 5_000_000);
        for wrong in [i64::MIN, 0, last, last + 1, last + ROOM, last + ROOM + 1] {
            let mut times = vec![4_000_000; 9_000];
            times[8_999] = wrong;
            let places = before(next, Some(last), &times);
            assert!(is_ordered(&places) && places[0] > last, "{wrong}");
        }
        // There is none: they stay between the two.
        let places = before(1_003, Some(1_000), &[1_001; 5]);
        assert_eq!(places, [1_001, 1_001, 1_001, 1_001, 1_002]);
        assert_eq!(before(1_001, Some(1_000), &[2; 2]), [1_001; 2]);
    }
}
