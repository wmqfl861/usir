// SPDX-License-Identifier: AGPL-3.0-only

//! Sets of sequence numbers and the receipts that describe them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::wire::MAX_JSON_INT;
use crate::frame::{Ack, Gap};

/// The most gap ranges in one receipt. A receipt for more gaps covers only
/// the sequence numbers up to the last one it can describe; the rest follows
/// in a later receipt.
pub const MAX_GAPS: usize = 64;

/// Sequence numbers from 1 upward: all of `1..=contiguous`, and some above.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeqSet {
    contiguous: u64,
    above: BTreeSet<u64>,
}

impl SeqSet {
    /// Adds `seq`; returns whether it was new. Zero is never a member.
    pub fn insert(&mut self, seq: u64) -> bool {
        if seq == 0 || self.contains(seq) {
            return false;
        }
        self.above.insert(seq);
        while self.above.first() == Some(&(self.contiguous + 1)) {
            self.above.pop_first();
            self.contiguous += 1;
        }
        true
    }

    /// Whether `seq` is a member.
    pub fn contains(&self, seq: u64) -> bool {
        seq != 0 && (seq <= self.contiguous || self.above.contains(&seq))
    }

    /// Every member up to here is in the set.
    pub fn contiguous(&self) -> u64 {
        self.contiguous
    }

    /// The highest member, 0 when empty.
    pub fn max(&self) -> u64 {
        self.above.last().copied().unwrap_or(self.contiguous)
    }

    /// The receipt for this set, about the peer's epoch `epoch`.
    pub fn to_ack(&self, epoch: u64) -> Ack {
        let mut gaps = Vec::new();
        let mut max_seq = self.contiguous;
        let mut next = self.contiguous + 1;
        for &seq in &self.above {
            if seq > next {
                if gaps.len() == MAX_GAPS {
                    break;
                }
                gaps.push(Gap {
                    first: next,
                    last: seq - 1,
                });
            }
            max_seq = seq;
            next = seq + 1;
        }
        Ack {
            epoch,
            acked_seq: self.contiguous,
            gaps,
            max_seq,
        }
    }
}

/// Whether `ack` is well-formed: numbers below 2^53, gaps ascending, apart,
/// and between `acked_seq` and `max_seq`, each followed by a received number.
pub fn ack_is_valid(ack: &Ack) -> bool {
    if ack.epoch > MAX_JSON_INT
        || ack.max_seq > MAX_JSON_INT
        || ack.max_seq < ack.acked_seq
        || ack.gaps.len() > MAX_GAPS
    {
        return false;
    }
    let mut floor = ack.acked_seq;
    for gap in &ack.gaps {
        // A gap starts after a received number and ends before one.
        if gap.first <= floor || gap.last < gap.first || gap.last >= ack.max_seq {
            return false;
        }
        floor = gap.last + 1;
    }
    true
}

/// Whether a well-formed `ack` says that `seq` was received.
pub fn ack_covers(ack: &Ack, seq: u64) -> bool {
    if seq == 0 || seq > ack.max_seq {
        return false;
    }
    seq <= ack.acked_seq || !ack.gaps.iter().any(|gap| gap.first <= seq && seq <= gap.last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(seqs: &[u64]) -> SeqSet {
        let mut set = SeqSet::default();
        for &seq in seqs {
            set.insert(seq);
        }
        set
    }

    #[test]
    fn contiguous_members_collapse() {
        let s = set(&[3, 1, 2, 5]);
        assert_eq!(s.contiguous(), 3);
        assert_eq!(s.max(), 5);
        assert!(s.contains(2) && s.contains(5));
        assert!(!s.contains(4) && !s.contains(0) && !s.contains(6));
        let mut s = s;
        assert!(!s.insert(2), "already a member");
        assert!(!s.insert(0), "zero is never a member");
        assert!(s.insert(4));
        assert_eq!((s.contiguous(), s.max()), (5, 5));
    }

    #[test]
    fn receipts_list_the_gaps() {
        let ack = set(&[1, 2, 3, 5, 8, 9]).to_ack(7);
        assert_eq!(ack.epoch, 7);
        assert_eq!(ack.acked_seq, 3);
        assert_eq!(ack.gaps, [Gap { first: 4, last: 4 }, Gap { first: 6, last: 7 }]);
        assert_eq!(ack.max_seq, 9);
        assert!(ack_is_valid(&ack));
        for seq in 1..=10 {
            assert_eq!(ack_covers(&ack, seq), [1, 2, 3, 5, 8, 9].contains(&seq), "seq {seq}");
        }
        assert_eq!(SeqSet::default().to_ack(0), Ack::default());
        assert!(ack_is_valid(&Ack::default()));
    }

    #[test]
    fn long_receipts_stop_at_the_last_gap_they_can_hold() {
        let seqs: Vec<u64> = (1..=200).map(|n| n * 2).collect();
        let ack = set(&seqs).to_ack(0);
        assert_eq!(ack.gaps.len(), MAX_GAPS);
        assert!(ack_is_valid(&ack));
        assert_eq!(ack.max_seq, 2 * MAX_GAPS as u64);
        assert!(ack_covers(&ack, 2 * MAX_GAPS as u64));
        assert!(
            !ack_covers(&ack, 2 * MAX_GAPS as u64 + 2),
            "described by a later receipt"
        );
    }

    #[test]
    fn malformed_receipts_are_recognized() {
        let gap = |first, last| Gap { first, last };
        let ack = |acked_seq, gaps: Vec<Gap>, max_seq| Ack {
            epoch: 0,
            acked_seq,
            gaps,
            max_seq,
        };
        assert!(!ack_is_valid(&ack(5, vec![], 4)), "max below the cumulative ack");
        assert!(
            !ack_is_valid(&ack(5, vec![gap(5, 6)], 9)),
            "gap overlaps the cumulative ack"
        );
        assert!(!ack_is_valid(&ack(5, vec![gap(7, 6)], 9)), "gap backwards");
        assert!(!ack_is_valid(&ack(5, vec![gap(7, 9)], 9)), "gap reaches the maximum");
        assert!(!ack_is_valid(&ack(5, vec![gap(7, 7), gap(8, 8)], 9)), "gaps touch");
        assert!(
            !ack_is_valid(&ack(5, vec![gap(8, 8), gap(7, 7)], 9)),
            "gaps out of order"
        );
        assert!(ack_is_valid(&ack(5, vec![gap(6, 6), gap(8, 8)], 9)));
        let many = (0..=MAX_GAPS as u64).map(|n| gap(2 * n + 2, 2 * n + 2)).collect();
        assert!(!ack_is_valid(&ack(1, many, 1_000)), "too many gaps");
        assert!(!ack_is_valid(&ack(1, vec![], MAX_JSON_INT + 1)), "beyond JSON integers");
        let mut far = ack(1, vec![], 1);
        far.epoch = MAX_JSON_INT + 1;
        assert!(!ack_is_valid(&far), "epoch beyond JSON integers");
    }
}
