// SPDX-License-Identifier: AGPL-3.0-only

//! Mnemonics of identity seeds (contracts/formats/identity.md).
//!
//! BIP-39 encoding of the 16-byte seed only: the seed and 4 checksum bits are
//! 12 indices of 11 bits into the English or the Simplified Chinese word list.
//! The word lists are compiled in from `contracts/formats/bip39/`, whose
//! SHA-256 identity.md pins.
//!
//! A mnemonic is the seed in other words, so what this module hands out is
//! wiped when dropped, and so is what it builds while reading one.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use sha2::{Digest as _, Sha256};
use unicode_normalization::UnicodeNormalization as _;
use zeroize::Zeroizing;

use crate::seed::{IdentitySeed, SEED_BYTES};

/// Words of a mnemonic.
pub const WORDS: usize = 12;
/// The most words that [`complete`] gives.
pub const MAX_COMPLETIONS: usize = 8;

const ENGLISH: &str = include_str!("../../../contracts/formats/bip39/english.txt");
const CHINESE_SIMPLIFIED: &str = include_str!("../../../contracts/formats/bip39/chinese_simplified.txt");

/// The two word lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    /// `bip39/english.txt`.
    English,
    /// `bip39/chinese_simplified.txt`; every word is one character.
    ChineseSimplified,
}

struct WordList {
    words: Vec<&'static str>,
    index: HashMap<&'static str, u16>,
}

impl Language {
    /// The name the test vectors use.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::ChineseSimplified => "chinese_simplified",
        }
    }

    fn list(self) -> &'static WordList {
        static ENGLISH_LIST: OnceLock<WordList> = OnceLock::new();
        static CHINESE_LIST: OnceLock<WordList> = OnceLock::new();
        let (cell, text) = match self {
            Self::English => (&ENGLISH_LIST, ENGLISH),
            Self::ChineseSimplified => (&CHINESE_LIST, CHINESE_SIMPLIFIED),
        };
        cell.get_or_init(|| {
            let words: Vec<&'static str> = text.lines().collect();
            let index = words.iter().enumerate().map(|(i, w)| (*w, i as u16)).collect();
            WordList { words, index }
        })
    }

    /// The 2048 words, in order.
    pub fn words(self) -> &'static [&'static str] {
        &self.list().words
    }

    /// Whether `word` is in the list, written as the list has it.
    fn has(self, word: &str) -> bool {
        self.list().index.contains_key(word)
    }

    /// The list that `word`, the first of a mnemonic, is looked up in.
    fn of_first(word: &str) -> Self {
        if word.is_ascii() {
            Self::English
        } else {
            Self::ChineseSimplified
        }
    }
}

/// Why a typed mnemonic is refused. [`MnemonicError::code`] gives the reason
/// code of `contracts/testvectors/identity/mnemonic.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MnemonicError {
    /// Not exactly 12 words.
    WrongWordCount,
    /// A word that is not in the list of the first word.
    UnknownWord,
    /// The checksum bits do not match.
    BadChecksum,
}

impl MnemonicError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::WrongWordCount => "wrong_word_count",
            Self::UnknownWord => "unknown_word",
            Self::BadChecksum => "bad_checksum",
        }
    }
}

impl fmt::Display for MnemonicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for MnemonicError {}

fn checksum(seed: &[u8; SEED_BYTES]) -> u16 {
    u16::from(Sha256::digest(seed)[0] >> 4)
}

/// The 12 words of `seed`.
pub fn words(seed: &IdentitySeed, language: Language) -> Zeroizing<Vec<String>> {
    let seed_bits = Zeroizing::new(u128::from_be_bytes(*seed.expose()));
    let check = checksum(seed.expose());
    let list = language.words();
    let words = (0..WORDS)
        .map(|i| {
            // The 132 bits are the seed and then the checksum. The first 11
            // words take only seed bits; the last takes 7 seed bits and the
            // 4 checksum bits.
            let index = if i < WORDS - 1 {
                (*seed_bits >> (128 - 11 * (i + 1))) & 0x7ff
            } else {
                ((*seed_bits & 0x7f) << 4) | u128::from(check)
            };
            list[index as usize].to_owned()
        })
        .collect();
    Zeroizing::new(words)
}

/// The mnemonic as the app shows it: the words separated by one space.
pub fn to_text(seed: &IdentitySeed, language: Language) -> Zeroizing<String> {
    Zeroizing::new(words(seed, language).join(" "))
}

/// Step 1 of reading: invisible format characters that pasted text may
/// carry. U+200B is not among them; it separates words.
fn is_invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{ad}' | '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
    )
}

/// Step 3: Unicode White_Space, and the zero width space.
fn is_separator(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{200b}'
}

fn typed_words(text: &str) -> Zeroizing<Vec<String>> {
    let visible = Zeroizing::new(text.chars().filter(|c| !is_invisible(*c)).collect::<String>());
    let normalized = Zeroizing::new(visible.nfkc().collect::<String>());
    let mut words = Zeroizing::new(Vec::new());
    for token in normalized.split(is_separator).filter(|t| !t.is_empty()) {
        if token.is_ascii() {
            words.push(token.to_ascii_lowercase());
        } else {
            words.extend(token.chars().map(String::from));
        }
    }
    words
}

/// Reads a mnemonic the user typed, in the order of identity.md.
pub fn parse(text: &str) -> Result<(Language, IdentitySeed), MnemonicError> {
    let words = typed_words(text);
    read(&words)
}

fn read(words: &[String]) -> Result<(Language, IdentitySeed), MnemonicError> {
    if words.len() != WORDS {
        return Err(MnemonicError::WrongWordCount);
    }
    let language = Language::of_first(&words[0]);
    let index = &language.list().index;
    let mut bits = Zeroizing::new(0u128);
    let mut last = Zeroizing::new(0u16);
    for (i, word) in words.iter().enumerate() {
        let value = *index.get(word.as_str()).ok_or(MnemonicError::UnknownWord)?;
        if i < WORDS - 1 {
            *bits = (*bits << 11) | u128::from(value);
        } else {
            *last = value;
        }
    }
    // 121 bits so far; the last word adds 7 seed bits and the 4 checksum bits.
    let seed_bits = Zeroizing::new((*bits << 7) | u128::from(*last >> 4));
    let seed = Zeroizing::new(seed_bits.to_be_bytes());
    if *last & 0xf != checksum(&seed) {
        return Err(MnemonicError::BadChecksum);
    }
    Ok((language, IdentitySeed::from_bytes(*seed)))
}

/// What a text amounts to while the user types it as a mnemonic.
pub struct Typed {
    /// The words in order, as [`parse`] reads them.
    pub words: Zeroizing<Vec<String>>,
    /// The list that most of the words are in; that of the first word when
    /// there is no telling.
    language: Language,
    /// What [`parse`] answers.
    pub problem: Option<MnemonicError>,
}

impl Typed {
    /// Reads `text` as far as it goes.
    pub fn new(text: &str) -> Self {
        let words = typed_words(text);
        let problem = read(&words).err();
        let count = |language: Language| words.iter().filter(|word| language.has(word)).count();
        let language = match count(Language::English).cmp(&count(Language::ChineseSimplified)) {
            Ordering::Greater => Language::English,
            Ordering::Less => Language::ChineseSimplified,
            Ordering::Equal => words.first().map_or(Language::English, |word| Language::of_first(word)),
        };
        Self {
            words,
            language,
            problem,
        }
    }

    /// Whether `word`, one of [`Self::words`], is in the list of the others.
    pub fn is_known(&self, word: &str) -> bool {
        self.language.has(word)
    }
}

/// The words of the two lists that begin with `prefix`, read like a typed
/// word: at most [`MAX_COMPLETIONS`], in the order of the lists. None for an
/// empty prefix.
pub fn complete(prefix: &str) -> Vec<&'static str> {
    let typed = typed_words(prefix);
    let [prefix] = typed.as_slice() else {
        return Vec::new();
    };
    [Language::English, Language::ChineseSimplified]
        .into_iter()
        .flat_map(Language::words)
        .copied()
        .filter(|word| word.starts_with(prefix.as_str()))
        .take(MAX_COMPLETIONS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha256_hex(text: &str) -> String {
        Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn the_word_lists_are_the_pinned_files() {
        assert_eq!(
            sha256_hex(ENGLISH),
            "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda"
        );
        assert_eq!(
            sha256_hex(CHINESE_SIMPLIFIED),
            "5c5942792bd8340cb8b27cd592f1015edf56a8c5b26276ee18a482428e7c5726"
        );
        for language in [Language::English, Language::ChineseSimplified] {
            assert_eq!(language.words().len(), 2048);
            assert_eq!(language.list().index.len(), 2048);
        }
    }

    #[test]
    fn bip39_known_answers() {
        let seed = IdentitySeed::from_bytes([0x7f; 16]);
        assert_eq!(
            to_text(&seed, Language::English).as_str(),
            "legal winner thank year wave sausage worth useful legal winner thank yellow"
        );
        assert_eq!(
            to_text(&IdentitySeed::from_bytes([0; 16]), Language::English)
                .split(' ')
                .next_back(),
            Some("about")
        );
    }

    #[test]
    fn invisible_characters_are_dropped_and_zero_width_spaces_separate() {
        let seed = IdentitySeed::from_bytes([0x7f; 16]);
        let text = to_text(&seed, Language::English);
        let with_marks: String = text
            .split(' ')
            .map(|w| format!("\u{feff}{}\u{ad}{}", &w[..1], &w[1..]))
            .collect::<Vec<_>>()
            .join("\u{200b}");
        let (_, read) = parse(&with_marks).unwrap();
        assert_eq!(read.expose(), seed.expose());
        // A zero width space inside a word splits it.
        let split = text.replacen("legal", "le\u{200b}gal", 1);
        assert_eq!(parse(&split).err(), Some(MnemonicError::WrongWordCount));
    }

    /// The words of `text`, with `?` in front of those that are not in the
    /// list of the others, and what is wrong with it.
    fn typed(text: &str) -> (String, Option<MnemonicError>) {
        let typed = Typed::new(text);
        let words = typed.words.iter().map(|word| {
            let mark = if typed.is_known(word) { "" } else { "?" };
            format!("{mark}{word}")
        });
        (words.collect::<Vec<_>>().join(" "), typed.problem)
    }

    #[test]
    fn what_is_typed_so_far_is_read_and_unknown_words_are_marked() {
        use MnemonicError::{BadChecksum, UnknownWord, WrongWordCount};
        assert_eq!(typed(""), (String::new(), Some(WrongWordCount)));
        assert_eq!(typed(" Legal  WINN"), ("legal ?winn".into(), Some(WrongWordCount)));
        assert_eq!(typed("山水ｈｕｏ"), ("山 水 ?h ?u ?o".into(), Some(WrongWordCount)));
        // The list is that of most of the words, not of the first, unless
        // there are as many of each.
        assert_eq!(typed("shan 水 火"), ("?shan 水 火".into(), Some(WrongWordCount)));
        assert_eq!(typed("山 legal"), ("山 ?legal".into(), Some(WrongWordCount)));
        assert_eq!(typed("legal 山"), ("legal ?山".into(), Some(WrongWordCount)));
        assert_eq!(
            typed("légal winner thank year wave sausage"),
            (
                "?l ?é ?g ?a ?l winner thank year wave sausage".into(),
                Some(WrongWordCount)
            )
        );
        let seed = IdentitySeed::from_bytes([0x7f; 16]);
        for language in [Language::English, Language::ChineseSimplified] {
            let text = to_text(&seed, language);
            assert_eq!(typed(&text), (text.to_string(), None));
            let (first, rest) = text.split_once(' ').unwrap();
            let swapped = format!("{rest} {first}");
            assert_eq!(typed(&swapped), (swapped.clone(), Some(BadChecksum)));
            let strange = format!("? {rest}");
            assert_eq!(typed(&strange), (format!("?{strange}"), Some(UnknownWord)));
        }
        // Eleven words of one list and one of the other.
        let mixed = to_text(&seed, Language::English).replacen("legal", "山", 1);
        assert_eq!(typed(&mixed), (format!("?{mixed}"), Some(UnknownWord)));
    }

    #[test]
    fn a_word_is_completed_from_its_beginning() {
        assert_eq!(complete("abs"), ["absent", "absorb", "abstract", "absurd"]);
        assert_eq!(complete(" ABS"), complete("abs"));
        assert_eq!(complete("ａｂｓ"), complete("abs"));
        assert_eq!(complete("a").len(), MAX_COMPLETIONS);
        assert_eq!(complete("a")[..2], ["abandon", "ability"]);
        assert_eq!(complete("zoo"), ["zoo"]);
        assert_eq!(complete("山"), ["山"]);
        for nothing in ["", " ", "zooo", "ab le", "山水", "é"] {
            assert_eq!(complete(nothing), Vec::<&str>::new(), "{nothing:?}");
        }
        // Four letters tell the English words apart.
        for word in Language::English.words() {
            let four = &word[..word.len().min(4)];
            let begun = complete(four).into_iter().filter(|w| w.len() > 4 || *w == *word);
            assert!(
                begun.clone().count() <= 1 || word.len() < 4,
                "{word}: {:?}",
                begun.collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn round_trips() {
        for byte in [0u8, 0x5a, 0xff] {
            let seed = IdentitySeed::from_bytes([byte; 16]);
            for language in [Language::English, Language::ChineseSimplified] {
                let (read_language, read) = parse(&to_text(&seed, language)).unwrap();
                assert_eq!((read_language, read.expose()), (language, seed.expose()));
            }
        }
    }
}
