// SPDX-License-Identifier: AGPL-3.0-only

//! Traditional and simplified Chinese.
//!
//! The same word is written 桌遊 in one place and 桌游 in another, and nobody who searches
//! thinks of the other one. Searches, tags and keywords therefore go by the simplified
//! character alone. Several traditional characters share one, as 發 and 髮 share 发, so a few
//! words that differ in traditional writing count as the same, as they do in simplified.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Where the table comes from, its licence and its form are at its beginning.
const TABLE: &str = include_str!("chinese/simplified.txt");

static SIMPLIFIED: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for line in lines() {
        let mut chars = line.chars();
        if let Some(simplified) = chars.next() {
            map.extend(chars.map(|c| (c, simplified)));
        }
    }
    map
});

fn lines() -> impl Iterator<Item = &'static str> {
    TABLE.lines().filter(|line| !line.starts_with('#'))
}

/// The simplified form of a traditional character. Every other character stays as it is.
pub fn simplified(c: char) -> char {
    // None of the table's characters comes before the ideographs.
    if c < '\u{3400}' {
        return c;
    }
    SIMPLIFIED.get(&c).copied().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use unicode_normalization::UnicodeNormalization;

    use super::*;

    /// A character is either changed or what others are changed into, and has one place.
    /// Otherwise two that are both read as a third would not find each other.
    #[test]
    fn the_table_is_sound() {
        let mut seen = HashSet::new();
        for line in lines() {
            let chars: Vec<char> = line.chars().collect();
            assert!(chars.len() > 1, "{line:?}");
            for c in &chars {
                assert!(crate::text::is_cjk(*c), "{c:?}");
                assert!(seen.insert(*c), "{c} twice");
                assert!(c.nfkc().eq([*c]), "{c} is written differently by NFKC");
                assert_eq!(simplified(*c), chars[0], "{c}");
            }
        }
        assert!(seen.len() > 6000, "{}", seen.len());
    }

    #[test]
    fn traditional_characters_become_simplified() {
        let read = |s: &str| s.chars().map(simplified).collect::<String>();
        assert_eq!(read("週末桌遊、讀書會、籃球"), "周末桌游、读书会、篮球");
        // Several become one, and the forms of Taiwan and Hong Kong too.
        assert_eq!(
            read("發票 髮型 裡 裏 乾 幹 臺 檯"),
            "发票 发型 里 里 干 干 台 台"
        );
        assert_eq!(read("衞 衛 粧 妝 敍 敘"), "卫 卫 妆 妆 叙 叙");
        for same in [
            "周末桌游",
            "ゲーム好き",
            "한국어",
            "Board games",
            "👋",
            "",
            "俱具",
        ] {
            assert_eq!(read(same), same);
        }
    }
}
