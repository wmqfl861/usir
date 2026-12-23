// SPDX-License-Identifier: AGPL-3.0-only

//! The six digits that the old phone shows and the user types on the new
//! one, for an account that is no key identity
//! (docs/protocol/wp4-migration.md, section 4).
//!
//! They come from the channel and a random number of each phone. The old
//! phone commits itself to its number before it sees the other one, so
//! neither end can choose what the digits will be, and somebody between two
//! channels cannot make both show the same.

use sha2::{Digest as _, Sha256};

use super::frame::NONCE_BYTES;
use super::hello::{COMMIT_BYTES, HANDSHAKE_BYTES};

const COMMIT_LABEL: &[u8] = b"usir:migration-commit:v1";
const DIGITS_LABEL: &[u8] = b"usir:migration-digits:v1";
/// How many there are.
pub const DIGITS: usize = 6;

/// What the old phone puts into its hello for its number `old`.
pub fn commitment(handshake: &[u8; HANDSHAKE_BYTES], old: &[u8; NONCE_BYTES]) -> [u8; COMMIT_BYTES] {
    let mut hash = Sha256::new();
    hash.update(COMMIT_LABEL);
    hash.update(handshake);
    hash.update(old);
    hash.finalize().into()
}

/// The digits for the number `old` of the old phone and `new` of the new one.
pub fn digits(handshake: &[u8; HANDSHAKE_BYTES], old: &[u8; NONCE_BYTES], new: &[u8; NONCE_BYTES]) -> String {
    let mut hash = Sha256::new();
    hash.update(DIGITS_LABEL);
    hash.update(handshake);
    hash.update(old);
    hash.update(new);
    let hash: [u8; 32] = hash.finalize().into();
    let (first, _) = hash.split_first_chunk().expect("32 bytes");
    format!("{:06}", u64::from_be_bytes(*first) % 1_000_000)
}

/// The digits in what the user typed: full-width ones count as well, and
/// everything between them is left out. `None` when they are not six.
pub fn typed(text: &str) -> Option<String> {
    let digits: String = text
        .chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '\u{ff10}'..='\u{ff19}' => char::from_digit(u32::from(c) - 0xff10, 10),
            _ => None,
        })
        .take(DIGITS + 1)
        .collect();
    (digits.len() == DIGITS).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digits_depend_on_everything() {
        let (handshake, old, new) = ([1; 32], [2; 32], [3; 32]);
        let these = digits(&handshake, &old, &new);
        assert_eq!(these.len(), DIGITS);
        assert_eq!(digits(&handshake, &old, &new), these);
        assert_ne!(digits(&[4; 32], &old, &new), these);
        assert_ne!(digits(&handshake, &[4; 32], &new), these);
        assert_ne!(digits(&handshake, &old, &[4; 32]), these);
        assert_ne!(digits(&handshake, &new, &old), these);
        assert_ne!(commitment(&handshake, &old), commitment(&handshake, &new));
        assert_ne!(commitment(&handshake, &old), commitment(&new, &old));
    }

    #[test]
    fn digits_keep_their_leading_zeros() {
        let short = (0u8..=255)
            .map(|n| digits(&[n; 32], &[0; 32], &[0; 32]))
            .find(|digits| digits.starts_with('0'));
        let short = short.expect("one in ten begins with a zero");
        assert_eq!(short.len(), DIGITS);
        assert!(short.bytes().all(|digit| digit.is_ascii_digit()));
    }

    #[test]
    fn typed_digits_are_read_as_people_write_them() {
        for text in ["012345", " 012 345\n", "０１２３４５", "012-345", "０1２3４5"] {
            assert_eq!(typed(text).as_deref(), Some("012345"), "{text:?}");
        }
        for text in ["", "12345", "0123456", "abcdef", "一二三四五六", "٠١٢٣٤٥"] {
            assert_eq!(typed(text), None, "{text:?}");
        }
    }
}
