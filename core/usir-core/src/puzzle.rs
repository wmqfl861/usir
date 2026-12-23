// SPDX-License-Identifier: AGPL-3.0-only

//! The puzzles with which a server keeps programs from signing up in masses
//! (C3 `Challenge`): looking for some bytes with which Argon2id gives a hash
//! that starts with enough zero bits.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use tokio::sync::mpsc;
use usir_types::server_api::{Challenge, ChallengeAnswer};
use usir_types::{Result, UsirError};

/// What the hashed text begins with; the bytes that are looked for follow.
const LABEL: &[u8; 11] = b"usir:pow:v1";

/// The most threads that look for a solution of one puzzle.
const MAX_THREADS: u32 = 4;

/// The most memory that these take together, unless one alone needs more.
const MAX_MEMORY_KIB: u32 = 64 * 1024;

/// Looks for what solves `challenge`, on several threads at once. That takes
/// two to the power of its `difficulty` tries on average; `tries` counts
/// them. Dropping the future stops it.
///
/// Fails with `Internal` when the phone does not have the memory for it.
pub async fn solve(challenge: &Challenge, tries: &Arc<AtomicU64>) -> Result<ChallengeAnswer> {
    let puzzle = Puzzle::new(challenge)?;
    let threads = threads(challenge.memory_kib);
    let stop = StopOnDrop::default();
    let (found, mut solutions) = mpsc::channel(1);
    for first in 0..threads {
        let search = Search {
            puzzle: puzzle.clone(),
            first: first.into(),
            step: threads.into(),
            stop: Arc::clone(&stop.0),
            tries: Arc::clone(tries),
            found: found.clone(),
        };
        let started = thread::Builder::new()
            .name("usir-puzzle".to_owned())
            .spawn(move || search.run());
        // The others can do without it.
        if let Err(e) = started
            && first == 0
        {
            return Err(UsirError::internal(format!("puzzle: no thread: {}", e.kind())));
        }
    }
    drop(found);
    match solutions.recv().await {
        Some(solution) => Ok(ChallengeAnswer {
            challenge_id: challenge.challenge_id.clone(),
            solution,
        }),
        None => Err(UsirError::internal("puzzle: not enough memory")),
    }
}

/// How many threads look for a solution, each of which takes `memory_kib`.
fn threads(memory_kib: u32) -> u32 {
    let cores = thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
    cores.min(MAX_THREADS).min(MAX_MEMORY_KIB / memory_kib).max(1)
}

/// Tells the threads to stop once nobody waits for the solution.
#[derive(Default)]
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct Puzzle {
    params: Params,
    salt: [u8; 16],
    difficulty: u32,
}

impl Puzzle {
    fn new(challenge: &Challenge) -> Result<Self> {
        let params = Params::new(challenge.memory_kib, challenge.iterations, 1, Some(32));
        Ok(Self {
            params: params.map_err(|_| UsirError::internal("puzzle: parameters out of range"))?,
            salt: challenge.salt,
            difficulty: challenge.difficulty,
        })
    }

    /// The memory of a try; `None` when the phone does not have it.
    fn memory(&self) -> Option<Vec<Block>> {
        let mut memory = Vec::new();
        memory.try_reserve_exact(self.params.block_count()).ok()?;
        memory.resize(self.params.block_count(), Block::new());
        Some(memory)
    }

    /// The hash of `solution`.
    fn hash(&self, solution: &[u8], memory: &mut [Block]) -> [u8; 32] {
        let mut hash = [0u8; 32];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, self.params.clone())
            .hash_password_into_with_memory(&[LABEL, solution].concat(), &self.salt, &mut hash, memory)
            .expect("a text, a salt and a hash of allowed lengths");
        hash
    }

    fn is_solved_by(&self, solution: &[u8], memory: &mut [Block]) -> bool {
        zero_bits(&self.hash(solution, memory)) >= self.difficulty
    }
}

/// How many bits of `hash` are zero before the first that is not.
fn zero_bits(hash: &[u8; 32]) -> u32 {
    let zero_bytes = hash.iter().take_while(|byte| **byte == 0).count();
    let rest = hash.get(zero_bytes).map_or(0, |byte| byte.leading_zeros());
    zero_bytes as u32 * 8 + rest
}

/// One of the threads: it tries every `step`th number from `first` on.
struct Search {
    puzzle: Puzzle,
    first: u64,
    step: u64,
    stop: Arc<AtomicBool>,
    tries: Arc<AtomicU64>,
    found: mpsc::Sender<Vec<u8>>,
}

impl Search {
    fn run(self) {
        let Some(mut memory) = self.puzzle.memory() else {
            return;
        };
        let mut number = self.first;
        while !self.stop.load(Ordering::Relaxed) {
            let solution = number.to_be_bytes();
            self.tries.fetch_add(1, Ordering::Relaxed);
            if self.puzzle.is_solved_by(&solution, &mut memory) {
                // Another one may have been faster.
                let _ = self.found.try_send(solution.to_vec());
                return;
            }
            number += self.step;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn challenge(difficulty: u32) -> Challenge {
        Challenge {
            challenge_id: "not-a-real-challenge-id".to_owned(),
            memory_kib: 1024,
            iterations: 1,
            salt: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
            difficulty,
            valid_for: Duration::from_secs(600),
        }
    }

    /// The solved example of C3 (`x-usir-solved-example` in
    /// `client-auth.yaml`).
    #[test]
    fn hashes_as_the_contract_says() {
        let puzzle = Puzzle::new(&challenge(8)).unwrap();
        let mut memory = puzzle.memory().unwrap();
        let solution = 0x48u64.to_be_bytes();
        let hash = puzzle.hash(&solution, &mut memory);
        let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, "004538c1fe3036fa37d3bef56bed5c13bfa1e3fb9fb435c651ab6563df5a9500");
        assert!(puzzle.is_solved_by(&solution, &mut memory));
        // It is the first number that does.
        assert!((0..0x48u64).all(|number| !puzzle.is_solved_by(&number.to_be_bytes(), &mut memory)));
    }

    #[test]
    fn counts_zero_bits_from_the_first_one() {
        let mut hash = [0xff; 32];
        assert_eq!(zero_bits(&hash), 0);
        hash[0] = 0;
        assert_eq!(zero_bits(&hash), 8);
        hash[1] = 0b0001_0000;
        assert_eq!(zero_bits(&hash), 11);
        assert_eq!(zero_bits(&[0; 32]), 256);
    }

    #[tokio::test]
    async fn finds_a_solution_and_counts_the_tries() {
        let challenge = challenge(6);
        let tries = Arc::new(AtomicU64::new(0));
        let answer = solve(&challenge, &tries).await.unwrap();
        assert_eq!(answer.challenge_id, challenge.challenge_id);
        assert!(tries.load(Ordering::Relaxed) >= 1);
        let puzzle = Puzzle::new(&challenge).unwrap();
        assert!(puzzle.is_solved_by(&answer.solution, &mut puzzle.memory().unwrap()));
    }

    #[test]
    fn many_threads_only_while_the_memory_is_small() {
        assert_eq!(threads(Challenge::MAX_MEMORY_KIB), 1);
        assert_eq!(threads(MAX_MEMORY_KIB), 1);
        assert!((1..=MAX_THREADS).contains(&threads(8192)));
    }

    /// Nobody waits any more: the threads stop, however hard the puzzle is.
    #[tokio::test]
    async fn stops_when_nobody_waits() {
        let tries = Arc::new(AtomicU64::new(0));
        let challenge = challenge(Challenge::MAX_DIFFICULTY);
        {
            let solving = solve(&challenge, &tries);
            tokio::pin!(solving);
            let begun = futures::poll!(&mut solving);
            assert!(begun.is_pending());
        }
        // Each thread holds a counter until it has stopped.
        while Arc::strong_count(&tries) > 1 {
            thread::yield_now();
        }
    }
}
