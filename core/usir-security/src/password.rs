// SPDX-License-Identifier: AGPL-3.0-only

//! Passwords that people choose for a file (contracts/formats/backup.md).
//!
//! The same password typed with another input method can be other bytes, so a
//! password is normalized first: NFKC, then no white space at both ends.
//! Argon2id turns it into a key, slowly and with a lot of memory, because
//! whoever holds the file can try passwords for as long as they like.

use std::fmt;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use unicode_normalization::UnicodeNormalization as _;
use zeroize::{Zeroize as _, Zeroizing};

/// The least a new file's password has, in Unicode scalar values after
/// normalization. Reading a file does not look at the length.
pub const MIN_CHARS: usize = 12;

/// Bytes of a salt.
pub const SALT_BYTES: usize = 16;

/// A password, normalized. Wiped when dropped; `Debug` never shows it.
pub struct Password(Zeroizing<String>);

impl Password {
    /// The password as typed. NFKC comes before trimming: it turns the wide
    /// space of an input method into an ordinary one.
    pub fn new(typed: &str) -> Self {
        // Allocated once each, so that no shorter copy stays behind.
        let bytes = typed.nfkc().map(char::len_utf8).sum();
        let mut normalized = Zeroizing::new(String::with_capacity(bytes));
        normalized.extend(typed.nfkc());
        Self(Zeroizing::new(normalized.trim().to_owned()))
    }

    /// Whether it is long enough for a new file.
    pub fn is_long_enough(&self) -> bool {
        self.0.chars().nth(MIN_CHARS - 1).is_some()
    }

    /// The bytes that Argon2id gets. Keep the borrow short and never log them.
    pub fn expose(&self) -> &[u8] {
        self.0.as_bytes()
    }

    /// Argon2id of the password: 32 bytes. Takes about a second with
    /// [`KdfParams::EXPORT`] on a phone, and as much memory as the parameters
    /// say, so it does not belong on an async thread.
    pub fn stretch(&self, salt: &[u8; SALT_BYTES], params: KdfParams) -> Result<Zeroizing<[u8; 32]>, OutOfMemory> {
        let config =
            Params::new(params.memory_kib, params.passes, 1, Some(32)).expect("within the limits of KdfParams");
        // Allocated here, so that a phone without this much memory gets an
        // error, and so that it can be wiped: the key is a hash of its last
        // block.
        let mut memory = Memory(Vec::new());
        memory
            .0
            .try_reserve_exact(config.block_count())
            .map_err(|_| OutOfMemory)?;
        memory.0.resize(config.block_count(), Block::new());
        let mut key = Zeroizing::new([0u8; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, config)
            .hash_password_into_with_memory(self.expose(), salt, key.as_mut(), &mut memory.0)
            .expect("a password, a salt and a key of allowed lengths");
        Ok(key)
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

/// Argon2id's memory, wiped when dropped.
struct Memory(Vec<Block>);

impl Drop for Memory {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// The phone does not have the memory that a file's parameters ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfMemory;

impl fmt::Display for OutOfMemory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not enough memory to derive the key from the password")
    }
}

impl std::error::Error for OutOfMemory {}

/// How much memory and how many passes Argon2id takes, always with one lane.
/// Only what a reader accepts: a file can come from somebody else, and more
/// would use up the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfParams {
    memory_kib: u32,
    passes: u32,
}

impl KdfParams {
    /// What a new file uses: 128 MiB and 3 passes.
    pub const EXPORT: Self = Self {
        memory_kib: 131_072,
        passes: 3,
    };

    /// These parameters, or `None` if a reader does not accept them.
    pub fn new(memory_kib: u32, passes: u32) -> Option<Self> {
        let work = u64::from(memory_kib) * u64::from(passes);
        let accepted = (19_456..=524_288).contains(&memory_kib) && passes >= 2 && work <= 2_097_152;
        accepted.then_some(Self { memory_kib, passes })
    }

    /// The memory, in KiB.
    pub fn memory_kib(self) -> u32 {
        self.memory_kib
    }

    /// The passes over the memory.
    pub fn passes(self) -> u32 {
        self.passes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_normalized_and_counted_in_scalar_values() {
        assert_eq!(Password::new("\u{3000}ｐａｓｓ\u{a0}ｗｏｒｄ\n").expose(), b"pass word");
        assert!(!Password::new("password-12").is_long_enough());
        assert!(!Password::new(" password-12 ").is_long_enough());
        assert!(Password::new("password-123").is_long_enough());
        assert!(Password::new("一二三四五六七八九十一二").is_long_enough());
        assert_eq!(format!("{:?}", Password::new("password-123")), "Password(..)");
    }

    #[test]
    fn an_export_uses_parameters_that_a_reader_accepts() {
        let export = KdfParams::EXPORT;
        assert_eq!(KdfParams::new(export.memory_kib(), export.passes()), Some(export));
    }

    #[test]
    fn parameters_outside_the_range_are_refused() {
        for (memory_kib, passes) in [(19_456, 2), (19_456, 107), (524_288, 4), (524_288, 2)] {
            assert!(KdfParams::new(memory_kib, passes).is_some(), "{memory_kib} {passes}");
        }
        for (memory_kib, passes) in [
            (19_455, 2),
            (524_289, 2),
            (19_456, 1),
            (19_456, 0),
            (19_456, 108),
            (524_288, 5),
            (65_536, 65_537),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(KdfParams::new(memory_kib, passes), None, "{memory_kib} {passes}");
        }
    }
}
