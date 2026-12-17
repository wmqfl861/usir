// SPDX-License-Identifier: AGPL-3.0-only

//! Canonical JSON (contracts/formats/signing.md).
//!
//! The Matrix rules (no whitespace, keys sorted by code point, non-ASCII as
//! UTF-8, only the necessary escapes) with four limits that signers and
//! verifiers both apply: no floats, integers within ±(2^53−1), no duplicate
//! keys, and valid Unicode.
//!
//! [`parse`] reads JSON text the way a verifier must. Syntax errors, duplicate
//! keys and `NaN`/`Infinity` are reported where they occur; floats, integers
//! out of range and lone surrogates are reported once the text has parsed, the
//! first of them in document order, which is what the Python reference
//! implementation does. [`Value::to_canonical`] writes the bytes that are
//! signed.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

/// The largest integer allowed, 2^53 − 1.
pub const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// Nesting deeper than this is rejected as invalid JSON.
const MAX_DEPTH: usize = 128;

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
    /// Not JSON, or nested too deeply.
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
    pub fn to_canonical(&self) -> Result<String, CanonicalJsonError> {
        let mut out = String::new();
        write_value(self, &mut out)?;
        Ok(out)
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

fn write_value(value: &Value, out: &mut String) -> Result<(), CanonicalJsonError> {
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
                write_value(item, out)?;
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
                write_value(item, out)?;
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

    fn value(&mut self, depth: usize) -> Result<Value, CanonicalJsonError> {
        if depth > MAX_DEPTH {
            return Err(CanonicalJsonError::InvalidJson);
        }
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(Value::String),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b'N') if self.rest().starts_with("NaN") => Err(CanonicalJsonError::FloatNotAllowed),
            Some(b'I') if self.rest().starts_with("Infinity") => Err(CanonicalJsonError::FloatNotAllowed),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(CanonicalJsonError::InvalidJson),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, CanonicalJsonError> {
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
            let key = self.string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            self.skip_whitespace();
            let item = self.value(depth + 1)?;
            pairs.push((key, item));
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
        // Like the reference, which checks when the object is complete.
        let mut object = Object::new();
        for (key, item) in pairs {
            if object.insert(key, item).is_some() {
                return Err(CanonicalJsonError::DuplicateKey);
            }
        }
        Ok(Value::Object(object))
    }

    fn array(&mut self, depth: usize) -> Result<Value, CanonicalJsonError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.value(depth + 1)?);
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

    fn string(&mut self) -> Result<String, CanonicalJsonError> {
        self.expect(b'"')?;
        let mut out = String::new();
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
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => self.unicode_escape(&mut out)?,
                        _ => return Err(CanonicalJsonError::InvalidJson),
                    }
                }
                0x00..=0x1f => return Err(CanonicalJsonError::InvalidJson),
                _ => {
                    let ch = self.rest().chars().next().ok_or(CanonicalJsonError::InvalidJson)?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    /// After `\u`: one code point, or a surrogate pair written as two escapes.
    fn unicode_escape(&mut self, out: &mut String) -> Result<(), CanonicalJsonError> {
        let first = self.hex4()?;
        let code = match first {
            0xd800..=0xdbff if self.rest().starts_with("\\u") => {
                let save = self.pos;
                self.pos += 2;
                let second = self.hex4()?;
                if (0xdc00..=0xdfff).contains(&second) {
                    Some(0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00))
                } else {
                    // A lone high surrogate; the second escape is read on its own.
                    self.pos = save;
                    None
                }
            }
            0xd800..=0xdfff => None,
            _ => Some(first),
        };
        match code.and_then(char::from_u32) {
            Some(ch) => out.push(ch),
            None => {
                self.defer(CanonicalJsonError::InvalidUnicode);
                out.push(char::REPLACEMENT_CHARACTER);
            }
        }
        Ok(())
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
        let deep = "[".repeat(200) + &"]".repeat(200);
        assert_eq!(canonical(&deep), Err("invalid_json"));
        let ok = "[".repeat(100) + &"]".repeat(100);
        assert!(canonical(&ok).is_ok());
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
