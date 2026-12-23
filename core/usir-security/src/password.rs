// SPDX-License-Identifier: AGPL-3.0-only

//! Passwords that people choose, for a file (contracts/formats/backup.md) or
//! to restore a regular account with.
//!
//! The same password typed with another input method can be other bytes, so a
//! password is normalized first: NFKC, then no white space at both ends.
//! Argon2id turns it into a key, slowly and with a lot of memory, because
//! whoever holds the file can try passwords for as long as they like.

use std::fmt;

use argon2::{Algorithm, Argon2, Block, Params, Version};
use unicode_normalization::UnicodeNormalization as _;
use usir_types::Rng;
use zeroize::{Zeroize as _, Zeroizing};

/// The least a new password has, in Unicode scalar values after
/// normalization. Reading a file does not look at the length.
pub const MIN_CHARS: usize = 12;

/// The groups of a generated password, and the letters of each.
const GROUPS: usize = 4;
const GROUP_LETTERS: usize = 5;
/// What a generated password is made of: small letters, which every keyboard
/// has on its first page, without the ones that look like others or like
/// digits, and without vowels, so that they spell nothing.
const LETTERS: &[u8; 20] = b"bcdfghjkmnpqrstvwxyz";

/// Why a password will not do as a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weakness {
    /// It has fewer than [`MIN_CHARS`] characters.
    TooShort,
    /// It has digits only, of whatever script, or one or two different
    /// characters: whoever tries passwords tries these first.
    TooSimple,
}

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

    /// A new random one: four groups of five letters with hyphens between
    /// them, 86 bits. Hyphens, because a space inside a password counts, and
    /// people leave it out or type two. `rng` must be a secure random source.
    pub fn generate(rng: &dyn Rng) -> Self {
        // The largest multiple of their number that a byte can be below:
        // with the bytes above, some letters would come more often.
        const LIMIT: u8 = 240;
        let mut text = Zeroizing::new(String::with_capacity(GROUPS * (GROUP_LETTERS + 1) - 1));
        let mut byte = Zeroizing::new([0u8; 1]);
        for group in 0..GROUPS {
            if group > 0 {
                text.push('-');
            }
            for _ in 0..GROUP_LETTERS {
                rng.fill_bytes(byte.as_mut());
                while byte[0] >= LIMIT {
                    rng.fill_bytes(byte.as_mut());
                }
                text.push(char::from(LETTERS[usize::from(byte[0]) % LETTERS.len()]));
            }
        }
        Self(text)
    }

    /// Why it will not do as a new one, for a file or to restore an account
    /// with; `None` when it will. Never asked of a password that something
    /// was made with already.
    pub fn weakness(&self) -> Option<Weakness> {
        if self.0.chars().nth(MIN_CHARS - 1).is_none() {
            return Some(Weakness::TooShort);
        }
        let digits_only = self.0.chars().all(char::is_numeric);
        let mut chars = self.0.chars();
        let first = chars.next();
        let second = chars.find(|c| Some(*c) != first);
        let two_at_most = chars.all(|c| Some(c) == first || Some(c) == second);
        (digits_only || two_at_most).then_some(Weakness::TooSimple)
    }

    /// The password itself, to show a generated one. Keep the borrow short
    /// and never log it.
    pub fn text(&self) -> &str {
        &self.0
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
    use std::sync::atomic::{AtomicU8, Ordering};

    use super::*;

    #[test]
    fn a_password_is_normalized_and_counted_in_scalar_values() {
        assert_eq!(Password::new("\u{3000}ｐａｓｓ\u{a0}ｗｏｒｄ\n").expose(), b"pass word");
        assert_eq!(Password::new("password-12").weakness(), Some(Weakness::TooShort));
        assert_eq!(Password::new(" password-12 ").weakness(), Some(Weakness::TooShort));
        assert_eq!(Password::new("password-123").weakness(), None);
        assert_eq!(Password::new("一二三四五六七八九十一二").weakness(), None);
        assert_eq!(format!("{:?}", Password::new("password-123")), "Password(..)");
    }

    #[test]
    fn digits_alone_or_two_characters_are_too_simple() {
        for simple in [
            "123456789012",
            "１２３４５６７８９０１２",
            "٠١٢٣٤٥٦٧٨٩٠١",
            "aaaaaaaaaaaa",
            "abbbbbbbbbbb",
            "abababababab",
            "一一一一一一一一一一一二",
        ] {
            assert_eq!(Password::new(simple).weakness(), Some(Weakness::TooSimple), "{simple}");
        }
        for fine in ["12345678901a", "123456 789012", "abababababac", "caaaaaaaaaab"] {
            assert_eq!(Password::new(fine).weakness(), None, "{fine}");
        }
        // Length comes first.
        for short in ["", "1234", "aaaaaaaaaaa"] {
            assert_eq!(Password::new(short).weakness(), Some(Weakness::TooShort), "{short}");
        }
    }

    /// Every byte in turn, and again from the first.
    struct EveryByte(AtomicU8);

    impl Rng for EveryByte {
        fn fill_bytes(&self, dest: &mut [u8]) {
            for byte in dest {
                *byte = self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    #[test]
    fn a_generated_password_has_every_letter_as_likely_as_the_others() {
        let rng = EveryByte(0.into());
        // The bytes below 240 make twelve passwords. The sixteen above are
        // passed over, and the thirteenth begins with the first byte again.
        for _ in 0..13 {
            assert_eq!(Password::generate(&rng).text(), "bcdfg-hjkmn-pqrst-vwxyz");
        }
        assert_eq!(rng.0.load(Ordering::Relaxed), 20);

        let made = Password::generate(&rng);
        assert_eq!(made.weakness(), None);
        // Typed as it is shown, it is the same one.
        assert_eq!(Password::new(made.text()).expose(), made.expose());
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
