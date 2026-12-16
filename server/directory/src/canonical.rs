// SPDX-License-Identifier: AGPL-3.0-only

//! Strict JSON parsing and Matrix canonical JSON.
//!
//! The rules are those of contracts/formats/signing.md: no floats, integers
//! within ±(2^53−1), no duplicate keys, keys sorted by code point, no
//! insignificant whitespace. serde_json's string escaping is exactly the one
//! canonical JSON asks for (only `"`, `\` and control characters, with the
//! two-character forms where they exist and lowercase `\u00XX` otherwise).
//!
//! Keys are sorted here explicitly instead of relying on `serde_json::Map`
//! being a `BTreeMap`: another crate in the build could switch on serde_json's
//! `preserve_order` feature, which would silently change the map type.

use std::fmt;

use serde::de::{self, Deserialize, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// Largest integer allowed in canonical JSON: 2^53 − 1.
pub const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

#[derive(Debug, Clone, Copy, thiserror::Error, PartialEq, Eq)]
pub enum CanonicalError {
    #[error("floating point numbers are not allowed")]
    Float,
    #[error("integer out of range")]
    IntegerRange,
}

/// Parses JSON strictly: duplicate keys, floats and integers outside
/// ±(2^53−1) are errors.
pub fn parse_strict(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let value = StrictSeed.deserialize(&mut de)?;
    de.end()?;
    Ok(value)
}

/// Encodes a value as canonical JSON.
pub fn to_canonical(value: &Value) -> Result<Vec<u8>, CanonicalError> {
    let mut out = Vec::with_capacity(256);
    write_value(value, &mut out)?;
    Ok(out)
}

fn write_value(value: &Value, out: &mut Vec<u8>) -> Result<(), CanonicalError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&i) {
                    return Err(CanonicalError::IntegerRange);
                }
                out.extend_from_slice(i.to_string().as_bytes());
            } else if n.as_u64().is_some() {
                // Every u64 that does not fit an i64 is above 2^53 − 1.
                return Err(CanonicalError::IntegerRange);
            } else {
                return Err(CanonicalError::Float);
            }
        }
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            // `str` orders by UTF-8 bytes, which is the code point order.
            keys.sort_unstable();
            out.push(b'{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                write_value(&map[key], out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

fn write_string(s: &str, out: &mut Vec<u8>) {
    // Writing into a Vec cannot fail, and a &str always serialises.
    serde_json::to_writer(&mut *out, s).unwrap_or_default();
}

struct StrictSeed;

impl<'de> DeserializeSeed<'de> for StrictSeed {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(StrictVisitor)
    }
}

struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        StrictSeed.deserialize(deserializer).map(StrictValue)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value without floats or duplicate keys")
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Value, E> {
        if (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&v) {
            Ok(Value::from(v))
        } else {
            Err(E::custom("integer out of range"))
        }
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Value, E> {
        match i64::try_from(v) {
            Ok(i) => self.visit_i64(i),
            Err(_) => Err(E::custom("integer out of range")),
        }
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        // `-0` is the integer 0 (signing.md), but serde_json reports it as the
        // float -0.0, which it shares with the literal `-0.0`; both become 0.
        if v == 0.0 && v.is_sign_negative() {
            return Ok(Value::from(0));
        }
        Err(E::custom("floating point numbers are not allowed"))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(StrictValue(item)) = seq.next_element()? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Value, A::Error> {
        let mut map = Map::new();
        while let Some(key) = access.next_key::<String>()? {
            if map.contains_key(&key) {
                return Err(de::Error::custom("duplicate key in JSON object"));
            }
            let StrictValue(value) = access.next_value()?;
            map.insert(key, value);
        }
        Ok(Value::Object(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canon(s: &str) -> String {
        let v = parse_strict(s.as_bytes()).expect("valid");
        String::from_utf8(to_canonical(&v).expect("canonical")).expect("utf-8")
    }

    #[test]
    fn sorts_keys_and_strips_whitespace() {
        assert_eq!(
            canon(r#"{ "b": 1, "a": [ true, null ] }"#),
            r#"{"a":[true,null],"b":1}"#
        );
    }

    #[test]
    fn sorts_by_code_point_not_utf16() {
        // U+FF61 sorts before U+1F600 by code point, but after it in UTF-16.
        assert_eq!(
            canon("{\"\u{1F600}\":1,\"\u{FF61}\":2}"),
            "{\"\u{FF61}\":2,\"\u{1F600}\":1}"
        );
    }

    #[test]
    fn escapes_like_matrix() {
        assert_eq!(
            canon(r#"{"a":"\u0001\n\"\\é\u007f"}"#),
            "{\"a\":\"\\u0001\\n\\\"\\\\é\u{7f}\"}"
        );
    }

    #[test]
    fn rejects_duplicate_keys() {
        assert!(parse_strict(br#"{"a":1,"a":2}"#).is_err());
        assert!(parse_strict(br#"{"x":{"a":1,"a":1}}"#).is_err());
    }

    #[test]
    fn rejects_floats_and_large_integers() {
        assert!(parse_strict(b"1.0").is_err());
        assert!(parse_strict(b"1e2").is_err());
        assert!(parse_strict(b"9007199254740992").is_err());
        assert!(parse_strict(b"-9007199254740992").is_err());
        assert_eq!(canon("9007199254740991"), "9007199254740991");
        assert_eq!(canon("-9007199254740991"), "-9007199254740991");
    }

    #[test]
    fn rejects_trailing_data_and_lone_surrogates() {
        assert!(parse_strict(b"{} {}").is_err());
        assert!(parse_strict(br#""\ud800""#).is_err());
    }

    /// The shared test vectors of contracts/testvectors/signing/canonical-json.json.
    #[test]
    fn shared_test_vectors() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/signing/canonical-json.json"
        );
        let file: Value = serde_json::from_slice(&std::fs::read(path).expect("vectors"))
            .expect("vector file is JSON");
        let cases = file["cases"].as_array().expect("cases");
        assert!(!cases.is_empty());
        for case in cases {
            let id = case["id"].as_str().expect("id");
            let input = case["input"].as_str().expect("input");
            match case.get("canonical").and_then(Value::as_str) {
                Some(expected) => {
                    let value = parse_strict(input.as_bytes())
                        .unwrap_or_else(|e| panic!("{id}: should parse: {e}"));
                    let got = to_canonical(&value).unwrap_or_else(|e| panic!("{id}: {e}"));
                    assert_eq!(String::from_utf8(got).expect("utf-8"), expected, "{id}");
                }
                None => assert!(
                    parse_strict(input.as_bytes()).is_err(),
                    "{id}: should be rejected"
                ),
            }
        }
    }

    #[test]
    fn canonical_rejects_floats_built_in_code() {
        let v = serde_json::json!({"a": 1.5});
        assert_eq!(to_canonical(&v), Err(CanonicalError::Float));
    }
}
