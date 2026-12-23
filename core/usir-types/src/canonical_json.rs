// SPDX-License-Identifier: AGPL-3.0-only

//! Canonical JSON (contracts/formats/signing.md).
//!
//! The Matrix rules (no whitespace, keys sorted by code point, non-ASCII as
//! UTF-8, only the necessary escapes) with five limits that signers and
//! verifiers both apply: no floats, integers within ±(2^53−1), no duplicate
//! keys, valid Unicode, and at most 128 levels of objects and arrays.
//!
//! [`parse`] reads JSON text the way a verifier must. Syntax errors, nesting
//! too deep, duplicate keys and `NaN`/`Infinity` are reported where they
//! occur; floats, integers out of range and lone surrogates are reported once
//! the text has parsed, the first of them in document order, which is what the
//! Python reference implementation does. Keys are compared as the text wrote
//! them, so two keys with different lone surrogates are not duplicates.
//! [`Value::to_canonical`] writes the bytes that are signed and applies the
//! same limits to a value built in code.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

/// The largest integer allowed, 2^53 − 1.
pub const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// The most levels of objects and arrays; the outermost one is level 1.
/// Deeper nesting is rejected as invalid JSON.
pub const MAX_DEPTH: usize = 128;

/// A JSON object. The keys are kept in code point order: the byte order of
/// UTF-8, which is how `String` compares.
pub type Object = BTreeMap<String, Value>;

/// A JSON value within the limits of canonical JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// An integer. [`Value::to_canonical`] rejects it outside ±(2^53−1).
    Integer(i64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Value>),
    /// An object.
    Object(Object),
}

/// Why a value is not canonical JSON. [`CanonicalJsonError::code`] gives the
/// reason code of the test vectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanonicalJsonError {
    /// Not JSON, or objects and arrays nested more than 128 levels deep.
    InvalidJson,
    /// A number with a fraction or an exponent, or `NaN` or `Infinity`.
    FloatNotAllowed,
    /// An integer outside ±(2^53−1).
    IntegerOutOfRange,
    /// The same key twice in one object.
    DuplicateKey,
    /// A lone surrogate.
    InvalidUnicode,
}

impl CanonicalJsonError {
    /// The reason code of `contracts/testvectors/signing/canonical-json.json`.
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidJson => "invalid_json",
            Self::FloatNotAllowed => "float_not_allowed",
            Self::IntegerOutOfRange => "integer_out_of_range",
            Self::DuplicateKey => "duplicate_key",
            Self::InvalidUnicode => "invalid_unicode",
        }
    }
}

impl fmt::Display for CanonicalJsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for CanonicalJsonError {}

impl Value {
    /// The object, if this is one.
    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Self::Object(object) => Some(object),
            _ => None,
        }
    }

    /// The string, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// The integer, if this is one.
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(n) => Some(*n),
            _ => None,
        }
    }

    /// The items, if this is an array.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The canonical form, as text. Its UTF-8 bytes are what is signed.
    /// Refuses integers outside ±(2^53−1) and nesting deeper than
    /// [`MAX_DEPTH`], which a value built in code can have.
    pub fn to_canonical(&self) -> Result<String, CanonicalJsonError> {
        let mut out = String::new();
        write_value(self, 0, &mut out)?;
        Ok(out)
    }

    /// Whether the value is within the limits of canonical JSON.
    pub fn is_canonical(&self) -> bool {
        self.to_canonical().is_ok()
    }

    /// The value of JSON that something else parsed, such as the Matrix SDK.
    /// `None` when it holds a number this type cannot: one with a fraction
    /// or an exponent, or an integer beyond 64 bits. The other limits are
    /// for [`Value::is_canonical`]; duplicate keys are gone already.
    pub fn from_json(json: &serde_json::Value) -> Option<Self> {
        Some(match json {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(*value),
            serde_json::Value::Number(number) => Self::Integer(number.as_i64()?),
            serde_json::Value::String(text) => Self::String(text.clone()),
            serde_json::Value::Array(items) => Self::Array(items.iter().map(Self::from_json).collect::<Option<_>>()?),
            serde_json::Value::Object(fields) => Self::Object(
                fields
                    .iter()
                    .map(|(key, value)| Some((key.clone(), Self::from_json(value)?)))
                    .collect::<Option<_>>()?,
            ),
        })
    }

    /// The value for something that takes parsed JSON, such as the Matrix
    /// SDK.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(value) => (*value).into(),
            Self::Integer(value) => (*value).into(),
            Self::String(text) => text.as_str().into(),
            Self::Array(items) => items.iter().map(Self::to_json).collect(),
            Self::Object(fields) => fields
                .iter()
                .map(|(key, value)| (key.clone(), value.to_json()))
                .collect(),
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::String(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::String(text)
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Self {
        Self::Integer(n)
    }
}

impl From<Object> for Value {
    fn from(object: Object) -> Self {
        Self::Object(object)
    }
}

impl From<Vec<Value>> for Value {
    fn from(items: Vec<Value>) -> Self {
        Self::Array(items)
    }
}

/// `level` is how many objects and arrays hold `value`.
fn write_value(value: &Value, level: usize, out: &mut String) -> Result<(), CanonicalJsonError> {
    if matches!(value, Value::Array(_) | Value::Object(_)) && level >= MAX_DEPTH {
        return Err(CanonicalJsonError::InvalidJson);
    }
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Integer(n) => {
            if !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(n) {
                return Err(CanonicalJsonError::IntegerOutOfRange);
            }
            let _ = write!(out, "{n}");
        }
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(item, level + 1, out)?;
            }
            out.push(']');
        }
        Value::Object(object) => {
            out.push('{');
            for (i, (key, item)) in object.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                write_value(item, level + 1, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Parses JSON text with the limits of canonical JSON.
pub fn parse(text: &str) -> Result<Value, CanonicalJsonError> {
    let mut parser = Parser {
        text,
        pos: 0,
        deferred: None,
    };
    parser.skip_whitespace();
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.pos != text.len() {
        return Err(CanonicalJsonError::InvalidJson);
    }
    match parser.deferred {
        Some(error) => Err(error),
        None => Ok(value),
    }
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    /// The first error that is reported only once the text has parsed.
    deferred: Option<CanonicalJsonError>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn rest(&self) -> &str {
        &self.text[self.pos..]
    }

    fn defer(&mut self, error: CanonicalJsonError) {
        self.deferred.get_or_insert(error);
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), CanonicalJsonError> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(CanonicalJsonError::InvalidJson)
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, CanonicalJsonError> {
        if self.rest().starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(CanonicalJsonError::InvalidJson)
        }
    }

    /// `level` is how many objects and arrays hold the value.
    fn value(&mut self, level: usize) -> Result<Value, CanonicalJsonError> {
        match self.peek() {
            Some(b'{' | b'[') if level >= MAX_DEPTH => Err(CanonicalJsonError::InvalidJson),
            Some(b'{') => self.object(level),
            Some(b'[') => self.array(level),
            Some(b'"') => self.string_into(None).map(Value::String),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b'N') if self.rest().starts_with("NaN") => Err(CanonicalJsonError::FloatNotAllowed),
            Some(b'I') if self.rest().starts_with("Infinity") => Err(CanonicalJsonError::FloatNotAllowed),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(CanonicalJsonError::InvalidJson),
        }
    }

    fn object(&mut self, level: usize) -> Result<Value, CanonicalJsonError> {
        self.expect(b'{')?;
        let mut pairs = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(Object::new()));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(CanonicalJsonError::InvalidJson);
            }
            let mut raw = Vec::new();
            let key = self.string_into(Some(&mut raw))?;
            self.skip_whitespace();
            self.expect(b':')?;
            self.skip_whitespace();
            let item = self.value(level + 1)?;
            pairs.push((raw, key, item));
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(CanonicalJsonError::InvalidJson),
            }
        }
        // Like the reference, which checks when the object is complete. The
        // keys are compared as written: a lone surrogate became U+FFFD in
        // `key`, but not in `raw`, and the parse fails on it anyway.
        let mut seen = std::collections::BTreeSet::new();
        let mut object = Object::new();
        for (raw, key, item) in pairs {
            if !seen.insert(raw) {
                return Err(CanonicalJsonError::DuplicateKey);
            }
            object.insert(key, item);
        }
        Ok(Value::Object(object))
    }

    fn array(&mut self, level: usize) -> Result<Value, CanonicalJsonError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.value(level + 1)?);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(CanonicalJsonError::InvalidJson),
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self) -> Result<Value, CanonicalJsonError> {
        let negative = self.peek() == Some(b'-');
        if negative {
            self.pos += 1;
            if self.rest().starts_with("Infinity") {
                return Err(CanonicalJsonError::FloatNotAllowed);
            }
        }
        let int_start = self.pos;
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(CanonicalJsonError::InvalidJson),
        }
        let int_end = self.pos;
        let mut float = false;
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if self.digits() == 0 {
                return Err(CanonicalJsonError::InvalidJson);
            }
            float = true;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(CanonicalJsonError::InvalidJson);
            }
            float = true;
        }
        if float {
            self.defer(CanonicalJsonError::FloatNotAllowed);
            return Ok(Value::Null);
        }
        let digits = &self.text[int_start..int_end];
        // 2^53 − 1 has 16 digits; anything longer is out of range.
        let magnitude = if digits.len() <= 16 {
            digits.parse::<i64>().ok()
        } else {
            None
        };
        match magnitude {
            Some(m) if m <= MAX_SAFE_INTEGER => Ok(Value::Integer(if negative { -m } else { m })),
            _ => {
                self.defer(CanonicalJsonError::IntegerOutOfRange);
                Ok(Value::Null)
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, CanonicalJsonError> {
        let hex = self
            .text
            .get(self.pos..self.pos + 4)
            .ok_or(CanonicalJsonError::InvalidJson)?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CanonicalJsonError::InvalidJson);
        }
        self.pos += 4;
        u32::from_str_radix(hex, 16).map_err(|_| CanonicalJsonError::InvalidJson)
    }

    /// Reads a string. With `raw`, also pushes its code points there as the
    /// text wrote them, lone surrogates included.
    fn string_into(&mut self, mut raw: Option<&mut Vec<u32>>) -> Result<String, CanonicalJsonError> {
        self.expect(b'"')?;
        let mut out = String::new();
        let mut push = |out: &mut String, ch: char, code: u32| {
            out.push(ch);
            if let Some(raw) = raw.as_deref_mut() {
                raw.push(code);
            }
        };
        loop {
            let Some(byte) = self.peek() else {
                return Err(CanonicalJsonError::InvalidJson);
            };
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let Some(escape) = self.peek() else {
                        return Err(CanonicalJsonError::InvalidJson);
                    };
                    self.pos += 1;
                    let ch = match escape {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let code = self.unicode_escape()?;
                            let ch = char::from_u32(code).unwrap_or_else(|| {
                                self.defer(CanonicalJsonError::InvalidUnicode);
                                char::REPLACEMENT_CHARACTER
                            });
                            push(&mut out, ch, code);
                            continue;
                        }
                        _ => return Err(CanonicalJsonError::InvalidJson),
                    };
                    push(&mut out, ch, u32::from(ch));
                }
                0x00..=0x1f => return Err(CanonicalJsonError::InvalidJson),
                _ => {
                    let ch = self.rest().chars().next().ok_or(CanonicalJsonError::InvalidJson)?;
                    push(&mut out, ch, u32::from(ch));
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    /// After `\u`: one code point, a surrogate pair written as two escapes,
    /// or a lone surrogate, which is not a `char`.
    fn unicode_escape(&mut self) -> Result<u32, CanonicalJsonError> {
        let first = self.hex4()?;
        if (0xd800..=0xdbff).contains(&first) && self.rest().starts_with("\\u") {
            let save = self.pos;
            self.pos += 2;
            let second = self.hex4()?;
            if (0xdc00..=0xdfff).contains(&second) {
                return Ok(0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00));
            }
            // A lone high surrogate; the second escape is read on its own.
            self.pos = save;
        }
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical(text: &str) -> Result<String, &'static str> {
        parse(text)
            .map_err(CanonicalJsonError::code)?
            .to_canonical()
            .map_err(CanonicalJsonError::code)
    }

    #[test]
    fn sorts_keys_and_drops_whitespace() {
        assert_eq!(
            canonical("{ \"b\" : [1, {\"d\":null,\"c\":true}], \"a\": \"x\" }").unwrap(),
            r#"{"a":"x","b":[1,{"c":true,"d":null}]}"#
        );
    }

    #[test]
    fn deferred_errors_lose_to_syntax_errors() {
        assert_eq!(canonical(r#"{"a":1.5,"b":}"#), Err("invalid_json"));
        assert_eq!(canonical(r#"{"a":1.5,"b":9007199254740992}"#), Err("float_not_allowed"));
        assert_eq!(
            canonical(r#"{"a":9007199254740992,"b":1.5}"#),
            Err("integer_out_of_range")
        );
        assert_eq!(canonical(r#"{"a":1,"a":2 x}"#), Err("invalid_json"));
        assert_eq!(canonical(r#"["\ud800", 1.5]"#), Err("invalid_unicode"));
    }

    #[test]
    fn numbers() {
        assert_eq!(canonical("-0").unwrap(), "0");
        assert_eq!(canonical("123456789012345678901234567890"), Err("integer_out_of_range"));
        assert_eq!(canonical("01"), Err("invalid_json"));
        assert_eq!(canonical("1."), Err("invalid_json"));
        assert_eq!(canonical("-Infinity"), Err("float_not_allowed"));
        assert_eq!(canonical("1E+2"), Err("float_not_allowed"));
    }

    #[test]
    fn strings() {
        assert_eq!(canonical(r#""\ud83d\ude00""#).unwrap(), "\"😀\"");
        assert_eq!(canonical(r#""\ude00""#), Err("invalid_unicode"));
        assert_eq!(canonical(r#""\ud83d\u0041""#), Err("invalid_unicode"));
        assert_eq!(canonical("\"a\u{1}b\""), Err("invalid_json"));
        assert_eq!(canonical(r#""\x""#), Err("invalid_json"));
        assert_eq!(canonical(r#""\u0001\u007f""#).unwrap(), "\"\\u0001\u{7f}\"");
    }

    #[test]
    fn deep_nesting_is_refused() {
        let nested = |n: usize| "[".repeat(n) + &"]".repeat(n);
        assert!(canonical(&nested(MAX_DEPTH)).is_ok());
        assert_eq!(canonical(&nested(MAX_DEPTH + 1)), Err("invalid_json"));
        assert_eq!(canonical(&nested(200)), Err("invalid_json"));
        // Scalars do not count: 128 levels of arrays around a number are fine.
        let around = "[".repeat(MAX_DEPTH) + "1" + &"]".repeat(MAX_DEPTH);
        assert!(canonical(&around).is_ok());
        let objects = "{\"a\":".repeat(MAX_DEPTH) + "{}" + &"}".repeat(MAX_DEPTH);
        assert_eq!(canonical(&objects), Err("invalid_json"));
    }

    #[test]
    fn values_built_in_code_are_held_to_the_depth_limit() {
        let mut value = Value::Array(Vec::new());
        for _ in 1..MAX_DEPTH {
            value = Value::Array(vec![value]);
        }
        assert!(value.is_canonical());
        let deeper = Value::Array(vec![value]);
        assert_eq!(deeper.to_canonical(), Err(CanonicalJsonError::InvalidJson));
    }

    #[test]
    fn keys_are_compared_as_written() {
        // Two different lone surrogates are two keys; the text is still refused for them.
        assert_eq!(canonical(r#"{"\ud800":1,"\udc00":2}"#), Err("invalid_unicode"));
        assert_eq!(canonical(r#"{"\ud800":1,"\ufffd":2}"#), Err("invalid_unicode"));
        assert_eq!(canonical(r#"{"\ud800":1,"\ud800":2}"#), Err("duplicate_key"));
        // A pair written as escapes is the same key as the character itself.
        assert_eq!(canonical("{\"\\ud83d\\ude00\":1,\"😀\":2}"), Err("duplicate_key"));
        assert_eq!(canonical(r#"{"\u0061":1,"a":2}"#), Err("duplicate_key"));
    }

    #[test]
    fn constructed_integers_are_checked_when_written() {
        assert_eq!(
            Value::Integer(MAX_SAFE_INTEGER + 1).to_canonical(),
            Err(CanonicalJsonError::IntegerOutOfRange)
        );
        assert_eq!(
            Value::Integer(i64::MIN).to_canonical(),
            Err(CanonicalJsonError::IntegerOutOfRange)
        );
    }
}
