// SPDX-License-Identifier: AGPL-3.0-only

//! Reads the signed list of Android versions, as
//! `contracts/formats/android-release.md` says. Nothing here trusts the text:
//! until its signature is checked it is what somebody has put in the way.

use std::collections::BTreeMap;

use reqwest::Url;
use usir_security::b64;
use usir_security::canonical_json::{self, Object, Value};
use usir_security::signing::{self, PublicKey};
use usir_types::Timestamp;

/// What the signature of a list is for.
const LIST_CTX: &str = "usir:android-release:v1";
/// What the signature of a new key is for.
const NEXT_KEY_CTX: &str = "usir:release-key-rotation:v1";

/// The longest list there is.
pub(crate) const MAX_BYTES: usize = 64 * 1024;
/// The most changes of the key that a list has.
const MAX_NEXT_KEYS: usize = 16;
const MAX_NAME_CHARS: usize = 64;
const MAX_NOTES_CHARS: usize = 4000;
/// The languages every list has its notes in.
const NOTES_IN: [&str; 2] = ["zh-Hans", "en"];

/// A version that the project has published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) version_code: u64,
    pub(crate) version_name: String,
    /// Where the package is.
    pub(crate) url: Url,
    pub(crate) sha256: [u8; 32],
    pub(crate) size: u64,
    /// An app older than this one does not work any more.
    pub(crate) min_version_code: u64,
    /// The API level of Android that it needs, if the list says so.
    pub(crate) min_sdk: Option<u32>,
    /// What is new, by language tag: plain text, one item to a line.
    pub(crate) notes: BTreeMap<String, String>,
    pub(crate) published_at: Timestamp,
}

/// Why a text is no list to go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Something else, such as the error page of a web server.
    NotAList,
    /// Signed for another purpose.
    WrongCtx,
    /// Not signed by the key that counts.
    BadSignature,
    /// Signed, and a field is missing or not as the format says.
    BadField,
}

impl Refused {
    /// The reason code of `contracts/testvectors/android-release/list.json`.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::NotAList => "not_a_list",
            Self::WrongCtx => "wrong_ctx",
            Self::BadSignature => "bad_signature",
            Self::BadField => "bad_field",
        }
    }
}

/// The version in the list, and the key that has signed it: the one that
/// counts from then on. `trusted` is the key that counted so far.
pub(crate) fn read(text: &str, trusted: &PublicKey) -> Result<(PublicKey, Release), Refused> {
    if text.len() > MAX_BYTES {
        return Err(Refused::NotAList);
    }
    let list = canonical_json::parse(text).map_err(|_| Refused::NotAList)?;
    let fields = list.as_object().ok_or(Refused::NotAList)?;
    if fields.get(signing::CTX).and_then(Value::as_str) != Some(LIST_CTX) {
        return Err(Refused::WrongCtx);
    }
    let key = current_key(fields, trusted)?;
    signing::verify(&list, LIST_CTX, &key).map_err(|_| Refused::BadSignature)?;
    let release = release(fields).ok_or(Refused::BadField)?;
    Ok((key, release))
}

/// The key that must have signed the list: from the one trusted so far, over
/// every later one that the key before it has signed. An item that the key of
/// the moment has not signed is an earlier change, or none at all.
fn current_key(list: &Object, trusted: &PublicKey) -> Result<PublicKey, Refused> {
    let Some(changes) = list.get("next_keys") else {
        return Ok(*trusted);
    };
    let changes = changes.as_array().ok_or(Refused::NotAList)?;
    if changes.is_empty() || changes.len() > MAX_NEXT_KEYS {
        return Err(Refused::NotAList);
    }
    let new_keys: Vec<PublicKey> = changes
        .iter()
        .map(|change| new_key(change).ok_or(Refused::NotAList))
        .collect::<Result<_, _>>()?;
    let mut key = *trusted;
    for (change, new) in changes.iter().zip(new_keys) {
        if signing::verify(change, NEXT_KEY_CTX, &key).is_ok() {
            key = new;
        }
    }
    Ok(key)
}

/// The key in an item of `next_keys`, if the item is as the format says.
fn new_key(change: &Value) -> Option<PublicKey> {
    let fields = change.as_object()?;
    number(fields, "v", 1)?;
    number(fields, "ts", 0)?;
    signing::sig_encoding_ok(fields.get(signing::SIG)?.as_str()?).then_some(())?;
    b64::decode_array(fields.get("public_key")?.as_str()?)
}

/// The fields of a list whose signature is right. It is what the project
/// meant to say; this only finds one that it signed by mistake, before
/// anything is done with half of it.
fn release(fields: &Object) -> Option<Release> {
    number(fields, "v", 1)?;
    let version_code = number(fields, "version_code", 1)?;
    let min_version_code = number(fields, "min_version_code", 1)?;
    if min_version_code > version_code {
        return None;
    }
    let min_sdk = match fields.contains_key("min_sdk") {
        true => Some(u32::try_from(number(fields, "min_sdk", 1)?).ok()?),
        false => None,
    };
    let mut notes = BTreeMap::new();
    for (language, note) in fields.get("notes")?.as_object()? {
        notes.insert(language.clone(), text(note, MAX_NOTES_CHARS)?);
    }
    if !NOTES_IN.iter().all(|language| notes.contains_key(*language)) {
        return None;
    }
    Some(Release {
        version_code,
        version_name: text(fields.get("version_name")?, MAX_NAME_CHARS)?,
        url: address(fields.get("url")?.as_str()?)?,
        sha256: hash(fields.get("sha256")?.as_str()?)?,
        size: number(fields, "size", 1)?,
        min_version_code,
        min_sdk,
        notes,
        published_at: Timestamp::from_millis(i64::try_from(number(fields, "ts", 0)?).ok()?),
    })
}

fn number(fields: &Object, name: &str, low: u64) -> Option<u64> {
    let value = u64::try_from(fields.get(name)?.as_integer()?).ok()?;
    (value >= low).then_some(value)
}

fn text(value: &Value, most: usize) -> Option<String> {
    let text = value.as_str()?;
    (!text.trim().is_empty() && text.chars().count() <= most).then(|| text.to_owned())
}

/// An https address without a name to log in with and without a fragment.
fn address(text: &str) -> Option<Url> {
    // `Url` would make a host of what comes after a third slash.
    let host_follows = text.strip_prefix("https://").is_some_and(|rest| !rest.starts_with('/'));
    if !host_follows || !text.bytes().all(|byte| byte.is_ascii_graphic()) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    let plain = url.username().is_empty() && url.password().is_none() && url.fragment().is_none();
    (plain && url.has_host()).then_some(url)
}

/// A SHA-256 in lower-case hex.
fn hash(text: &str) -> Option<[u8; 32]> {
    let digits: Vec<u8> = text
        .bytes()
        .map(|byte| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let (pairs, []) = digits.as_chunks::<2>() else {
        return None;
    };
    let bytes: Vec<u8> = pairs.iter().map(|[high, low]| high << 4 | low).collect();
    bytes.try_into().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::Value as Json;

    use super::*;

    const VECTORS: &str = include_str!("../../../contracts/testvectors/android-release/list.json");

    fn vectors() -> Json {
        serde_json::from_str(VECTORS).unwrap()
    }

    fn key(json: &Json) -> PublicKey {
        b64::decode_array(json.as_str().unwrap()).unwrap()
    }

    #[test]
    fn reads_like_the_vectors() {
        let vectors = vectors();
        let cases = vectors["read"].as_array().unwrap();
        assert!(cases.len() > 50);
        for case in cases {
            let id = &case["id"];
            let read = read(case["text"].as_str().unwrap(), &key(&case["trusted"]));
            if let Some(error) = case["error"].as_str() {
                assert_eq!(read.unwrap_err().code(), error, "{id}");
                continue;
            }
            let (signer, release) = read.unwrap_or_else(|refused| panic!("{id}: {}", refused.code()));
            assert_eq!(signer, key(&case["key"]), "{id}");
            let expected = &case["release"];
            assert_eq!(Some(release.version_code), expected["version_code"].as_u64(), "{id}");
            assert_eq!(
                Some(release.version_name.as_str()),
                expected["version_name"].as_str(),
                "{id}"
            );
            assert_eq!(Some(release.url.as_str()), expected["url"].as_str(), "{id}");
            assert_eq!(Some(release.size), expected["size"].as_u64(), "{id}");
            assert_eq!(
                Some(release.min_version_code),
                expected["min_version_code"].as_u64(),
                "{id}"
            );
            assert_eq!(release.min_sdk.map(u64::from), expected["min_sdk"].as_u64(), "{id}");
            assert_eq!(Some(release.published_at.as_millis()), expected["ts"].as_i64(), "{id}");
            let hex: String = release.sha256.iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(Some(hex.as_str()), expected["sha256"].as_str(), "{id}");
            assert_eq!(serde_json::to_value(&release.notes).unwrap(), expected["notes"], "{id}");
        }
    }

    #[test]
    fn a_list_that_goes_on_and_on_is_none() {
        let vectors = vectors();
        let case = &vectors["read"][0];
        let (text, trusted) = (case["text"].as_str().unwrap(), key(&case["trusted"]));
        let filled = |bytes: usize| format!("{text}{}", " ".repeat(bytes - text.len()));
        assert!(read(&filled(MAX_BYTES), &trusted).is_ok());
        assert_eq!(read(&filled(MAX_BYTES + 1), &trusted), Err(Refused::NotAList));
    }

    #[test]
    fn half_a_hash_is_none() {
        assert_eq!(hash(&"ab".repeat(32)), Some([0xab; 32]));
        for text in [
            "",
            "ab",
            &"ab".repeat(33),
            &"a".repeat(63),
            &"AB".repeat(32),
            &"é".repeat(32),
        ] {
            assert_eq!(hash(text), None, "{text}");
        }
    }
}
