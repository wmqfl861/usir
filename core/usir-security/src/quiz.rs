// SPDX-License-Identifier: AGPL-3.0-only

//! [`Quiz`]: which of the 12 words the user types again, to show that they
//! have written them down.

use usir_types::Rng;

use crate::mnemonic::WORDS;

/// How many words it asks for.
pub const ASKED: usize = 3;

/// Some places among the 12 words. They count from 1 and are in ascending
/// order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quiz([usize; ASKED]);

impl Quiz {
    /// Asks for any of the words.
    pub fn new(rng: &dyn Rng) -> Self {
        Self::among((1..=WORDS).collect(), rng)
    }

    /// Asks for others than this one did: after a wrong answer the user has
    /// seen the words once more.
    pub fn next(&self, rng: &dyn Rng) -> Self {
        Self::among((1..=WORDS).filter(|place| !self.0.contains(place)).collect(), rng)
    }

    /// The places, for [`StoredKey::has_words`](crate::stored_key::StoredKey::has_words).
    pub fn places(&self) -> &[usize] {
        &self.0
    }

    fn among(mut left: Vec<usize>, rng: &dyn Rng) -> Self {
        let mut places = [(); ASKED].map(|()| left.swap_remove(below(left.len(), rng)));
        places.sort_unstable();
        Self(places)
    }
}

/// A number below `n`, which is not more than 256, each as likely as the
/// others.
fn below(n: usize, rng: &dyn Rng) -> usize {
    // With the bytes above, some numbers would come more often.
    let limit = 256 - 256 % n;
    loop {
        let mut byte = [0];
        rng.fill_bytes(&mut byte);
        if usize::from(byte[0]) < limit {
            return usize::from(byte[0]) % n;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use usir_testkit::platform::SeededRng;

    use super::*;

    /// Gives these bytes, the last one first.
    struct Bytes(Mutex<Vec<u8>>);

    impl Rng for Bytes {
        fn fill_bytes(&self, dest: &mut [u8]) {
            dest.fill_with(|| self.0.lock().unwrap().pop().unwrap());
        }
    }

    #[test]
    fn no_number_comes_more_often() {
        for n in [1, 2, 7, 9, 12, 255, 256] {
            let mut times = vec![0; n];
            for byte in 0..=255 {
                // After a byte that would favor some numbers comes a zero.
                let rng = Bytes(Mutex::new(vec![0, byte]));
                let number = below(n, &rng);
                let is_first = rng.0.into_inner().unwrap().len() == 1;
                if is_first {
                    times[number] += 1;
                }
            }
            assert_eq!(times, vec![256 / n; n], "below {n}");
        }
    }

    #[test]
    fn every_word_is_asked_for_as_often() {
        let rng = SeededRng::new(1);
        let mut asked = [0; WORDS];
        for _ in 0..4000 {
            let quiz = Quiz::new(&rng);
            assert!(quiz.places().is_sorted_by(|a, b| a < b), "{quiz:?}");
            for place in quiz.places() {
                asked[place - 1] += 1;
            }
        }
        // 1000 each, give or take five standard deviations.
        assert!(asked.iter().all(|times| (863..=1137).contains(times)), "{asked:?}");
    }

    #[test]
    fn the_next_one_asks_for_others() {
        let rng = SeededRng::new(2);
        let mut quiz = Quiz::new(&rng);
        for _ in 0..200 {
            let next = quiz.next(&rng);
            assert!(next.places().iter().all(|place| !quiz.places().contains(place)));
            assert!(next.places().iter().all(|place| (1..=WORDS).contains(place)));
            assert!(next.places().is_sorted_by(|a, b| a < b), "{next:?}");
            quiz = next;
        }
    }
}
