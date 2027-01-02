// SPDX-License-Identifier: AGPL-3.0-only

//! Text normalisation, search tokens and the keyword filter.
//!
//! Search works on plain PostgreSQL, without language extensions: every card
//! is turned into an array of tokens with a GIN index, and a query matches the
//! cards whose tokens contain all of the query's tokens.
//!
//! - Chinese, Japanese and Korean have no spaces between words, so a run of
//!   these characters is indexed as single characters and as overlapping
//!   pairs. A query of one character looks for that character; a longer query
//!   looks for all of its pairs, which finds the phrase.
//! - Other scripts are split into words. A word is indexed with its prefixes
//!   from two characters on, so "photo" finds "photography".
//! - Category, tags and language become tokens with a `#` prefix, which text
//!   tokens can never have, so filters use the same index.
//!
//! Text is normalised with NFKC (full-width forms become ASCII, compatibility
//! characters fold) and lowercased, and its traditional Chinese characters are
//! read as the simplified ones, first of all: both when indexing and when
//! searching, and the same for keywords.

use unicode_normalization::UnicodeNormalization;

use crate::chinese;

/// Prefixes of a word are indexed up to this many characters.
pub const MAX_PREFIX_CHARS: usize = 20;
/// Longer query strings are cut to this many tokens.
pub const MAX_QUERY_TOKENS: usize = 32;

/// Whether the database can keep a string: PostgreSQL has no U+0000, neither in
/// text nor in JSONB.
pub fn is_storable(s: &str) -> bool {
    !s.contains('\0')
}

/// NFKC, lowercase, and simplified Chinese for traditional.
pub fn normalize(s: &str) -> String {
    s.nfkc()
        .flat_map(char::to_lowercase)
        .map(chinese::simplified)
        .collect()
}

/// Normalised form of a tag, its inner whitespace collapsed.
pub fn normalize_tag(s: &str) -> String {
    normalize(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a character belongs to a script written without spaces between
/// words: Han, kana, Hangul and Bopomofo.
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF      // Hangul Jamo
        | 0x2E80..=0x2FDF    // CJK radicals, Kangxi radicals
        | 0x3005..=0x3007    // 々 〆 〇
        | 0x3040..=0x30FF    // Hiragana, Katakana
        | 0x3100..=0x312F    // Bopomofo
        | 0x3130..=0x318F    // Hangul compatibility Jamo
        | 0x31A0..=0x31BF    // Bopomofo extended
        | 0x31F0..=0x31FF    // Katakana phonetic extensions
        | 0x3400..=0x4DBF    // CJK extension A
        | 0x4E00..=0x9FFF    // CJK unified ideographs
        | 0xA960..=0xA97F    // Hangul Jamo extended A
        | 0xAC00..=0xD7AF    // Hangul syllables
        | 0xD7B0..=0xD7FF    // Hangul Jamo extended B
        | 0xF900..=0xFAFF    // CJK compatibility ideographs
        | 0x20000..=0x323AF  // CJK extensions B to H
    )
}

enum Run {
    Cjk(Vec<char>),
    Word(Vec<char>),
}

fn runs(normalized: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let mut current: Option<Run> = None;
    for c in normalized.chars() {
        let kind = if is_cjk(c) {
            Some(true)
        } else if c.is_alphanumeric() {
            Some(false)
        } else {
            None
        };
        match (kind, &mut current) {
            (Some(true), Some(Run::Cjk(chars))) | (Some(false), Some(Run::Word(chars))) => {
                chars.push(c);
            }
            (Some(cjk), _) => {
                if let Some(run) = current.take() {
                    out.push(run);
                }
                current = Some(if cjk {
                    Run::Cjk(vec![c])
                } else {
                    Run::Word(vec![c])
                });
            }
            (None, _) => {
                if let Some(run) = current.take() {
                    out.push(run);
                }
            }
        }
    }
    if let Some(run) = current {
        out.push(run);
    }
    out
}

fn push_unique(tokens: &mut Vec<String>, token: String) {
    if !tokens.contains(&token) {
        tokens.push(token);
    }
}

/// Tokens under which a piece of text is indexed.
pub fn index_tokens(text: &str, tokens: &mut Vec<String>) {
    for run in runs(&normalize(text)) {
        match run {
            Run::Cjk(chars) => {
                for c in &chars {
                    push_unique(tokens, c.to_string());
                }
                for pair in chars.windows(2) {
                    push_unique(tokens, pair.iter().collect());
                }
            }
            Run::Word(chars) => {
                if chars.len() == 1 {
                    push_unique(tokens, chars[0].to_string());
                }
                for len in 2..=chars.len().min(MAX_PREFIX_CHARS) {
                    push_unique(tokens, chars[..len].iter().collect());
                }
            }
        }
    }
}

/// Tokens that a card must contain to match a query string.
pub fn query_tokens(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for run in runs(&normalize(query)) {
        match run {
            Run::Cjk(chars) if chars.len() == 1 => push_unique(&mut tokens, chars[0].to_string()),
            Run::Cjk(chars) => {
                for pair in chars.windows(2) {
                    push_unique(&mut tokens, pair.iter().collect());
                }
            }
            Run::Word(chars) => {
                let len = chars.len().min(MAX_PREFIX_CHARS);
                push_unique(&mut tokens, chars[..len].iter().collect());
            }
        }
    }
    tokens.truncate(MAX_QUERY_TOKENS);
    tokens
}

/// Filter token for an interest category key.
pub fn category_token(key: &str) -> String {
    format!("#c:{key}")
}

/// Filter token for a tag.
pub fn tag_token(tag: &str) -> String {
    format!("#t:{}", normalize_tag(tag))
}

/// Filter tokens for a language tag: the whole tag and its primary subtag, so
/// that `zh` finds both `zh-Hans` and `zh-Hant`.
pub fn lang_tokens(lang: &str) -> Vec<String> {
    let lang = lang.to_ascii_lowercase();
    let mut out = vec![format!("#l:{lang}")];
    if let Some((primary, _)) = lang.split_once('-') {
        out.push(format!("#l:{primary}"));
    }
    out
}

/// Filter token for a language given in a search request.
pub fn lang_query_token(lang: &str) -> String {
    format!("#l:{}", lang.to_ascii_lowercase())
}

/// The letters that are blank to the eye. There are two more, U+3164 and
/// U+FFA0, but NFKC has turned those into the second one.
const BLANK_LETTERS: [char; 2] = ['\u{115F}', '\u{1160}'];

/// Text with everything but letters and digits removed, for matching
/// keywords that someone tried to break up with spaces, punctuation or
/// characters that do not show.
fn compact(normalized: &str) -> String {
    normalized
        .chars()
        .filter(|c| c.is_alphanumeric() && !BLANK_LETTERS.contains(c))
        .collect()
}

/// The keyword filter. Keywords and text are normalised the same way; a
/// keyword matches when it occurs in the text, or when it occurs once spaces
/// and punctuation are removed from both.
#[derive(Debug, Clone, Default)]
pub struct KeywordFilter {
    keywords: Vec<(String, String, String)>,
}

impl KeywordFilter {
    pub fn new<I: IntoIterator<Item = S>, S: AsRef<str>>(keywords: I) -> Self {
        let mut list = Vec::new();
        for k in keywords {
            let original = k.as_ref().trim().to_owned();
            let normalized = normalize(&original);
            let compacted = compact(&normalized);
            if !normalized.trim().is_empty() {
                list.push((original, normalized, compacted));
            }
        }
        KeywordFilter { keywords: list }
    }

    /// The first keyword found in any of the texts.
    pub fn first_match(&self, texts: &[&str]) -> Option<&str> {
        if self.keywords.is_empty() {
            return None;
        }
        let normalized: Vec<String> = texts.iter().map(|t| normalize(t)).collect();
        let joined = normalized.join("\n");
        let compacted = compact(&joined);
        self.keywords
            .iter()
            .find(|(_, n, c)| {
                joined.contains(n.as_str()) || (!c.is_empty() && compacted.contains(c.as_str()))
            })
            .map(|(original, _, _)| original.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(text: &str) -> Vec<String> {
        let mut t = Vec::new();
        index_tokens(text, &mut t);
        t
    }

    fn matches(text: &str, query: &str) -> bool {
        let idx = index(text);
        let q = query_tokens(query);
        !q.is_empty() && q.iter().all(|t| idx.contains(t))
    }

    #[test]
    fn chinese_phrases_are_found() {
        let name = "周末桌游爱好者俱乐部";
        assert!(matches(name, "桌游"));
        assert!(matches(name, "桌游爱好"));
        assert!(matches(name, "游"));
        assert!(matches(name, "俱乐部"));
        assert!(!matches(name, "桌球"));
        assert!(!matches(name, "游桌"));
    }

    #[test]
    fn traditional_and_simplified_find_each_other() {
        for (text, query) in [
            ("週末桌遊愛好者俱樂部", "桌游爱好"),
            ("周末桌游爱好者俱乐部", "桌遊愛好"),
            ("週末桌遊愛好者俱樂部", "桌遊"),
            ("臺北、台中的讀書會", "台北 读书会"),
            ("头发护理", "頭髮"),
            ("玩遊戲", "游"),
            // A second code point for 車, which NFKC turns into the first.
            ("\u{F902}友會", "车友"),
        ] {
            assert!(matches(text, query), "{query} in {text}");
        }
        assert!(!matches("週末桌遊愛好者俱樂部", "桌球"));
        assert_eq!(tag_token("桌遊"), tag_token("桌游"));
        assert_eq!(tag_token("桌遊"), "#t:桌游");
    }

    #[test]
    fn words_match_by_prefix_and_case() {
        assert!(matches("Street Photography Club", "photo"));
        assert!(matches("Street Photography Club", "PHOTOGRAPHY"));
        assert!(matches("Street Photography Club", "club street"));
        assert!(!matches("Street Photography Club", "graphy"));
        // One letter finds only the word that is no longer.
        assert!(matches("C 语言学习", "c"));
        assert!(!matches("Chess Club", "c"));
    }

    #[test]
    fn mixed_and_full_width_text() {
        let text = "Ｒｕｓｔ编程学习群2025";
        assert!(matches(text, "rust"));
        assert!(matches(text, "编程"));
        assert!(matches(text, "2025"));
        assert!(matches("ゲーム好きの集まり", "ゲーム"));
        assert!(matches("한국어 스터디", "스터디"));
    }

    #[test]
    fn empty_queries_have_no_tokens() {
        assert!(query_tokens("  !!  ").is_empty());
        assert!(query_tokens("").is_empty());
    }

    #[test]
    fn query_is_bounded() {
        let long: String = "字".repeat(500);
        assert!(query_tokens(&long).len() <= MAX_QUERY_TOKENS);
        let words = (0..100)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(query_tokens(&words).len(), MAX_QUERY_TOKENS);
    }

    #[test]
    fn filter_tokens() {
        assert_eq!(tag_token(" 桌游  周末 "), "#t:桌游 周末");
        assert_eq!(tag_token("ＢｏａｒｄＧａｍｅｓ"), "#t:boardgames");
        assert_eq!(lang_tokens("zh-Hans"), vec!["#l:zh-hans", "#l:zh"]);
        assert_eq!(lang_query_token("zh-Hans"), "#l:zh-hans");
        assert_eq!(category_token("games"), "#c:games");
    }

    #[test]
    fn keyword_filter() {
        let f = KeywordFilter::new(["赌博", "Casino", "  "]);
        assert_eq!(f.first_match(&["线上赌博群"]), Some("赌博"));
        assert_eq!(f.first_match(&["fun", "best ＣＡＳＩＮＯ"]), Some("Casino"));
        assert_eq!(f.first_match(&["c a s i n o night"]), Some("Casino"));
        assert_eq!(f.first_match(&["赌 博"]), Some("赌博"));
        for hidden in [
            '\u{200B}',
            '\u{200D}',
            '\u{202E}',
            '\u{FE0F}',
            '\u{2800}',
            '\u{E0061}',
            '\u{115F}',
            '\u{1160}',
            '\u{3164}',
            '\u{FFA0}',
        ] {
            let text = format!("线上赌{hidden}{hidden}博群");
            assert_eq!(f.first_match(&[&text]), Some("赌博"), "{hidden:?}");
        }
        // One form of it is enough, and the operator sees the one that was entered.
        let either = KeywordFilter::new(["赌博", "發票"]);
        assert_eq!(either.first_match(&["線上賭 博群"]), Some("赌博"));
        assert_eq!(either.first_match(&["代开发票"]), Some("發票"));
        assert_eq!(either.first_match(&["代開發票"]), Some("發票"));
        // Whoever pastes a keyword may paste such a character with it.
        let pasted = KeywordFilter::new(["赌\u{3164}博\u{200B}"]);
        assert_eq!(
            pasted.first_match(&["线上赌博群"]),
            Some("赌\u{3164}博\u{200B}")
        );
        assert_eq!(f.first_match(&["桌游"]), None);
        assert_eq!(KeywordFilter::default().first_match(&["anything"]), None);
    }
}
