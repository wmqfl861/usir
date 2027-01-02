// SPDX-License-Identifier: AGPL-3.0-only

//! The community card: listing data and search result (`CommunityCard` in
//! contracts/http/common.yaml).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ids, text};

pub const MAX_NAME_CHARS: usize = 64;
pub const MAX_DESCRIPTION_CHARS: usize = 1000;
pub const MAX_TAGS: usize = 5;
pub const MAX_TAG_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub server_name: String,
    pub space_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub category: String,
    pub tags: Vec<String>,
    pub lang: String,
    pub join_mode: String,
    pub member_count: i64,
    pub updated_ts: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CardError {
    #[error("the card is not an object or misses a required field: {0}")]
    Shape(&'static str),
    #[error("the card is for another community")]
    WrongCommunity,
    #[error("invite-only communities cannot be listed")]
    InviteOnly,
}

impl CardError {
    pub fn reason(&self) -> &'static str {
        match self {
            CardError::Shape(_) => "card_invalid",
            CardError::WrongCommunity => "card_for_other_community",
            CardError::InviteOnly => "invite_only",
        }
    }
}

/// A text of the card, one that the database can keep.
fn text_of<'a>(value: &'a Value, key: &'static str) -> Result<&'a str, CardError> {
    value
        .as_str()
        .filter(|s| text::is_storable(s))
        .ok_or(CardError::Shape(key))
}

fn str_field<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &'static str,
) -> Result<&'a str, CardError> {
    text_of(obj.get(key).unwrap_or(&Value::Null), key)
}

fn int_field(obj: &serde_json::Map<String, Value>, key: &'static str) -> Result<i64, CardError> {
    match obj.get(key).and_then(Value::as_i64) {
        Some(v) if v >= 0 => Ok(v),
        _ => Err(CardError::Shape(key)),
    }
}

fn opt_str_field(
    obj: &serde_json::Map<String, Value>,
    key: &'static str,
) -> Result<Option<String>, CardError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => text_of(value, key).map(|s| Some(s.to_owned())),
    }
}

/// Whether a string is a category key: `^[a-z][a-z0-9_]{0,31}$`.
pub fn is_category_key(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && s.len() <= 32
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Whether a string is a BCP 47 tag of the shape the contracts accept:
/// `^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$`, at most 35 characters.
pub fn is_lang(s: &str) -> bool {
    if s.len() > 35 {
        return false;
    }
    let mut parts = s.split('-');
    let primary = parts.next().unwrap_or_default();
    (2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_mxc_uri(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("mxc://") else {
        return false;
    };
    let Some((server, media)) = rest.split_once('/') else {
        return false;
    };
    s.len() <= 255
        && !server.is_empty()
        && !media.is_empty()
        && media
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl Card {
    /// Reads and checks the card served for `server_name` and `space_id`.
    /// Unknown fields are ignored, as the contracts require.
    pub fn from_listing(
        value: &Value,
        server_name: &str,
        space_id: &str,
    ) -> Result<Card, CardError> {
        let obj = value.as_object().ok_or(CardError::Shape("card"))?;
        if str_field(obj, "server_name")? != server_name || str_field(obj, "space_id")? != space_id
        {
            return Err(CardError::WrongCommunity);
        }
        let name = str_field(obj, "name")?.trim().to_owned();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(CardError::Shape("name"));
        }
        let description = opt_str_field(obj, "description")?;
        if description
            .as_ref()
            .is_some_and(|d| d.chars().count() > MAX_DESCRIPTION_CHARS)
        {
            return Err(CardError::Shape("description"));
        }
        let avatar = opt_str_field(obj, "avatar")?;
        if avatar.as_ref().is_some_and(|a| !is_mxc_uri(a)) {
            return Err(CardError::Shape("avatar"));
        }
        let category = str_field(obj, "category")?;
        if !is_category_key(category) {
            return Err(CardError::Shape("category"));
        }
        let tags_value = obj
            .get("tags")
            .and_then(Value::as_array)
            .ok_or(CardError::Shape("tags"))?;
        let mut tags = Vec::with_capacity(tags_value.len());
        for t in tags_value {
            let tag = text_of(t, "tags")?.trim().to_owned();
            if tag.is_empty() || tag.chars().count() > MAX_TAG_CHARS || tags.contains(&tag) {
                return Err(CardError::Shape("tags"));
            }
            tags.push(tag);
        }
        if tags.is_empty() || tags.len() > MAX_TAGS {
            return Err(CardError::Shape("tags"));
        }
        let lang = str_field(obj, "lang")?;
        if !is_lang(lang) {
            return Err(CardError::Shape("lang"));
        }
        let join_mode = str_field(obj, "join_mode")?;
        match join_mode {
            "open" | "approval" => {}
            "invite" => return Err(CardError::InviteOnly),
            _ => return Err(CardError::Shape("join_mode")),
        }
        Ok(Card {
            server_name: server_name.to_owned(),
            space_id: space_id.to_owned(),
            name,
            description,
            avatar,
            category: category.to_owned(),
            tags,
            lang: lang.to_owned(),
            join_mode: join_mode.to_owned(),
            member_count: int_field(obj, "member_count")?,
            updated_ts: int_field(obj, "updated_ts")?,
        })
    }
}

/// Whether `s` is acceptable as a server name in requests.
pub fn valid_server_name(s: &str) -> bool {
    ids::is_server_name(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SPACE: &str = "!rc6MlFfypvz1vWbKpOUN3v5-zmP2vH7ZoX0uiA-1gCk";

    fn card() -> Value {
        json!({
            "server_name": "hs1.usir.test", "space_id": SPACE, "name": " 周末桌游 ",
            "description": "每周六线下桌游", "avatar": "mxc://hs1.usir.test/abc_DEF-1",
            "category": "games", "tags": ["桌游", "周末"], "lang": "zh-Hans",
            "join_mode": "open", "member_count": 12, "updated_ts": 1765900000000_i64,
            "future_field": {"ignored": true}
        })
    }

    #[test]
    fn reads_a_card() {
        let c = Card::from_listing(&card(), "hs1.usir.test", SPACE).expect("valid");
        assert_eq!(c.name, "周末桌游");
        assert_eq!(c.tags, vec!["桌游", "周末"]);
        let out = serde_json::to_value(&c).expect("serialise");
        assert!(out.get("future_field").is_none());
    }

    #[test]
    fn checks_fields() {
        let cases: Vec<(&str, Value, CardError)> = vec![
            (
                "server_name",
                json!("other.test"),
                CardError::WrongCommunity,
            ),
            ("name", json!(""), CardError::Shape("name")),
            ("name", json!("x".repeat(65)), CardError::Shape("name")),
            ("name", json!("a\0b"), CardError::Shape("name")),
            ("description", json!(1), CardError::Shape("description")),
            ("description", json!("a\0"), CardError::Shape("description")),
            (
                "description",
                json!("长".repeat(MAX_DESCRIPTION_CHARS + 1)),
                CardError::Shape("description"),
            ),
            ("avatar", json!("https://x/y"), CardError::Shape("avatar")),
            ("avatar", json!("mxc://x\0/y"), CardError::Shape("avatar")),
            ("avatar", json!("mxc:///y"), CardError::Shape("avatar")),
            ("avatar", json!("mxc://x/"), CardError::Shape("avatar")),
            ("avatar", json!("mxc://x/y?z"), CardError::Shape("avatar")),
            (
                "avatar",
                json!(format!("mxc://x/{}", "y".repeat(248))),
                CardError::Shape("avatar"),
            ),
            ("category", json!("Games"), CardError::Shape("category")),
            ("tags", json!([]), CardError::Shape("tags")),
            ("tags", json!(["a", "a"]), CardError::Shape("tags")),
            ("tags", json!(["a", "b\0"]), CardError::Shape("tags")),
            ("tags", json!(["a", " "]), CardError::Shape("tags")),
            (
                "tags",
                json!(["长".repeat(MAX_TAG_CHARS + 1)]),
                CardError::Shape("tags"),
            ),
            (
                "tags",
                json!(["a", "b", "c", "d", "e", "f"]),
                CardError::Shape("tags"),
            ),
            ("lang", json!("chinese!"), CardError::Shape("lang")),
            (
                "lang",
                json!(format!("zh{}", "-variants".repeat(4))),
                CardError::Shape("lang"),
            ),
            ("join_mode", json!("invite"), CardError::InviteOnly),
            ("join_mode", json!("knock"), CardError::Shape("join_mode")),
            ("member_count", json!(-1), CardError::Shape("member_count")),
            ("updated_ts", json!(1.5), CardError::Shape("updated_ts")),
        ];
        for (field, value, expected) in cases {
            let mut c = card();
            c[field] = value;
            assert_eq!(
                Card::from_listing(&c, "hs1.usir.test", SPACE),
                Err(expected),
                "{field}"
            );
        }
    }

    #[test]
    fn takes_the_longest_that_may_be() {
        let mut c = card();
        c["name"] = json!("长".repeat(MAX_NAME_CHARS));
        c["description"] = json!("长".repeat(MAX_DESCRIPTION_CHARS));
        c["avatar"] = json!(format!("mxc://x/{}", "y".repeat(247)));
        c["tags"] = json!(["一", "二", "三", "四", "五"].map(|t| t.repeat(MAX_TAG_CHARS)));
        c["lang"] = json!(format!("zh{}-abcde", "-variants".repeat(3)));
        let read = Card::from_listing(&c, "hs1.usir.test", SPACE).expect("valid");
        assert_eq!(read.tags.len(), MAX_TAGS);
        assert_eq!(read.lang.len(), 35);
    }

    #[test]
    fn langs_and_categories() {
        assert!(is_lang("zh-Hans"));
        assert!(is_lang("en"));
        assert!(is_lang("yue-HK"));
        assert!(!is_lang("e"));
        assert!(!is_lang("zh-"));
        assert!(is_category_key("board_games"));
        assert!(!is_category_key("_x"));
        assert!(!is_category_key(&"a".repeat(33)));
    }
}
