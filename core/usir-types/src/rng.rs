// SPDX-License-Identifier: AGPL-3.0-only

//! Random numbers.
//!
//! The real implementation (`usir_core::OsRng`) reads the operating system's
//! cryptographically secure generator, so keys may be generated with it.
//! `usir_testkit::platform::SeededRng` is reproducible and must never reach
//! production code; only `usir-core` assembles the real one.

/// A source of random bytes.
pub trait Rng: Send + Sync {
    /// Fills `dest` with random bytes.
    fn fill_bytes(&self, dest: &mut [u8]);

    /// A uniformly distributed `u64`.
    fn next_u64(&self) -> u64 {
        let mut bytes = [0u8; 8];
        self.fill_bytes(&mut bytes);
        u64::from_le_bytes(bytes)
    }

    /// A uniformly distributed `f64` in `[0, 1)`.
    fn next_f64(&self) -> f64 {
        // The top 53 bits fill the mantissa exactly.
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Max;

    impl Rng for Max {
        fn fill_bytes(&self, dest: &mut [u8]) {
            dest.fill(0xff);
        }
    }

    #[test]
    fn next_f64_stays_below_one() {
        assert_eq!(Max.next_u64(), u64::MAX);
        let x = Max.next_f64();
        assert!(x < 1.0 && x > 0.999_999);
    }
}
