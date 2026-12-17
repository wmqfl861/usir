// SPDX-License-Identifier: AGPL-3.0-only

//! What the signed objects of identity.md have in common: the three checks
//! every one of them starts with, and the pieces of their shape.

use crate::account_id;
use crate::b64;
use crate::canonical_json::{MAX_SAFE_INTEGER, Object, Value};
use crate::signing::{self, PublicKey};

/// How far a server accepts `ts` from its own clock, inclusive.
pub const MAX_SKEW_MS: i64 = 10 * 60 * 1000;

/// The first three steps of every order of checks in identity.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FirstCheck {
    /// Not an object, or outside the limits of canonical JSON.
    Malformed,
    /// Another `ctx`.
    WrongCtx,
    /// `v` is an integer above 1.
    UnsupportedVersion,
}

/// Step 1: an object within the limits of canonical JSON (a value built in
/// code can hold integers out of range or nest too deeply; text that breaks
/// the other limits does not parse). Step 2: its `ctx`. Step 3: `v` is not an
/// integer above 1.
pub(crate) fn first_checks<'a>(value: &'a Value, ctx: &str) -> Result<&'a Object, FirstCheck> {
    let object = value.as_object().ok_or(FirstCheck::Malformed)?;
    if !value.is_canonical() {
        return Err(FirstCheck::Malformed);
    }
    if object.get("ctx").and_then(Value::as_str) != Some(ctx) {
        return Err(FirstCheck::WrongCtx);
    }
    if newer_version(object) {
        return Err(FirstCheck::UnsupportedVersion);
    }
    Ok(object)
}

/// `v` is an integer above 1: made by a later version of the format.
pub(crate) fn newer_version(object: &Object) -> bool {
    object.get("v").and_then(Value::as_integer).is_some_and(|v| v > 1)
}

/// Every field of `required` and no others but those of `optional`.
pub(crate) fn has_fields(object: &Object, required: &[&str], optional: &[&str]) -> bool {
    required.iter().all(|f| object.contains_key(*f))
        && object
            .keys()
            .all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
}

pub(crate) fn is_v1(value: Option<&Value>) -> bool {
    value.and_then(Value::as_integer) == Some(1)
}

/// A time in milliseconds: an integer from 0 to 2^53 − 1.
pub(crate) fn ts_of(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_integer).filter(|ts| is_ts(*ts))
}

pub(crate) fn is_ts(ts: i64) -> bool {
    (0..=MAX_SAFE_INTEGER).contains(&ts)
}

pub(crate) fn key_of(value: Option<&Value>) -> Option<PublicKey> {
    b64::decode_array::<32>(value?.as_str()?)
}

pub(crate) fn sig_encoding_ok(object: &Object) -> bool {
    object
        .get("sig")
        .and_then(Value::as_str)
        .is_some_and(signing::sig_encoding_ok)
}

/// `ts` is at most 10 minutes from `now`, either way.
pub(crate) fn within_skew(ts: i64, now: i64) -> bool {
    ts.abs_diff(now) <= MAX_SKEW_MS.unsigned_abs()
}

/// A server name the app may sign: one by account-id.md, in lower case.
pub(crate) fn signable_server_name(name: &str) -> bool {
    account_id::is_server_name(name) && !name.bytes().any(|b| b.is_ascii_uppercase())
}

/// A new object with `v` 1 and its `ctx`, then `pairs`.
pub(crate) fn object_with(ctx: &str, pairs: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    object.insert("v".to_owned(), Value::Integer(1));
    object.insert("ctx".to_owned(), Value::from(ctx));
    for (key, value) in pairs {
        object.insert(key.to_owned(), value);
    }
    object
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skew_is_inclusive_and_cannot_overflow() {
        assert!(within_skew(MAX_SKEW_MS, 0));
        assert!(!within_skew(MAX_SKEW_MS + 1, 0));
        assert!(!within_skew(i64::MIN, i64::MAX));
        assert!(!within_skew(i64::MAX, i64::MIN));
    }

    #[test]
    fn server_names_to_sign_are_lower_case() {
        assert!(signable_server_name("hs1.usir.test"));
        assert!(signable_server_name("[::1]:8448"));
        assert!(!signable_server_name("HS1.usir.test"));
        assert!(!signable_server_name("hs1.usir.test/"));
        assert!(!signable_server_name(""));
    }
}
