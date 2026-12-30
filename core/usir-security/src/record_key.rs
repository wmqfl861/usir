// SPDX-License-Identifier: AGPL-3.0-only

//! The account's record key together with the identity it belongs to, as the
//! secret `org.usir.record_key` and the to-device message
//! `org.usir.device.record_key` hold it (contracts/formats/sealed-record.md,
//! "记录密钥").
//!
//! An account that resets its cryptographic identity, for example because a
//! phone was taken away, must not go on with the record key from before:
//! whoever has that one, together with the server, writes records that the
//! account believes. But secret storage and the password that opens it can
//! stay the same over a reset, and a server can show again what was there
//! before, or deliver a message late. So the master key that the record key
//! belongs to goes with it everywhere, and a device takes and uses it only
//! while it holds the private keys of that master key.
//!
//! The message takes along by what the phone knows the account's recovery keys
//! and recovery passwords again ([`HandOver`]).
//!
//! [`RecordKey`] itself, and what it seals, are in [`crate::sealed`].

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value as Json, json};
use zeroize::Zeroizing;

use crate::canonical_json::{self, Value};
use crate::sealed::RecordKey;
use crate::signed::{has_fields, is_v1, newer_version};
use crate::signing::PublicKey;
use crate::storage_keys::StorageKeys;

/// The secret of Matrix secret storage that holds the record key.
pub const RECORD_KEY_SECRET: &str = "org.usir.record_key";

/// The type of the to-device message that hands the record key to another
/// device of the account.
pub const RECORD_KEY_MESSAGE: &str = "org.usir.device.record_key";

const FIELDS: [&str; 3] = ["master_key", "record_key", "v"];

/// A record key and the cross-signing master key it belongs to: the one the
/// account had when the record key was made.
#[derive(Debug)]
pub struct BoundRecordKey {
    /// The record key.
    pub key: RecordKey,
    /// The master key.
    pub master_key: PublicKey,
}

impl BoundRecordKey {
    /// The value of the secret [`RECORD_KEY_SECRET`]: canonical JSON, which
    /// [`read_secret`](Self::read_secret) reads back.
    pub fn to_secret(&self) -> Zeroizing<String> {
        // Put together in memory that is wiped, at its full size at once, so
        // that growing leaves no copy behind. Neither key needs escaping.
        let mut text = Zeroizing::new(String::with_capacity(160));
        text.push_str(r#"{"master_key":""#);
        text.push_str(&encode_master_key(&self.master_key));
        text.push_str(r#"","record_key":""#);
        text.push_str(&self.key.to_text());
        text.push_str(r#"","v":1}"#);
        text
    }

    /// Reads the value of the secret [`RECORD_KEY_SECRET`] in the order of
    /// sealed-record.md. Any error means the same as no such secret, except
    /// that one with [`RecordKeyError::UnsupportedVersion`] is not
    /// rewritten: a newer app wrote it.
    pub fn read_secret(secret: &str) -> Result<Self, RecordKeyError> {
        use RecordKeyError::{BadEncoding, Malformed};
        let Ok(Value::Object(mut object)) = canonical_json::parse(secret) else {
            return Err(Malformed);
        };
        // Taken out, so that the copy that parsing made is wiped as well.
        let record_key = object.insert("record_key".to_owned(), Value::Null);
        let record_key = match record_key {
            Some(Value::String(text)) => Some(Zeroizing::new(text)),
            _ => None,
        };
        if newer_version(&object) {
            return Err(RecordKeyError::UnsupportedVersion);
        }
        let master_key = object.get("master_key").and_then(Value::as_str);
        let (Some(record_key), Some(master_key)) = (record_key, master_key) else {
            return Err(Malformed);
        };
        if !has_fields(&object, &FIELDS, &[]) || !is_v1(object.get("v")) {
            return Err(Malformed);
        }
        Ok(Self {
            key: RecordKey::from_text(&record_key).ok_or(BadEncoding)?,
            master_key: decode_master_key(master_key).ok_or(BadEncoding)?,
        })
    }

    /// The content of the message [`RECORD_KEY_MESSAGE`].
    pub fn to_content(&self) -> Json {
        json!({
            "v": 1,
            "master_key": encode_master_key(&self.master_key),
            "record_key": self.key.to_text().as_str(),
        })
    }

    /// Reads the content of the message [`RECORD_KEY_MESSAGE`]; fields that
    /// it does not know do not matter, as in every event. `None` for a later
    /// version and for anything that is no such content.
    pub fn from_content(content: &Json) -> Option<Self> {
        let content = content.as_object()?;
        if content.get("v").and_then(Json::as_i64) != Some(1) {
            return None;
        }
        Some(Self {
            key: RecordKey::from_text(content.get("record_key")?.as_str()?)?,
            master_key: decode_master_key(content.get("master_key")?.as_str()?)?,
        })
    }
}

/// What one device of the account hands to another: the message
/// [`RECORD_KEY_MESSAGE`].
pub(crate) struct HandOver {
    pub(crate) bound: BoundRecordKey,
    /// What it remembers of the recovery keys and recovery passwords of a
    /// regular account.
    pub(crate) storage_keys: StorageKeys,
}

impl HandOver {
    /// The content of the message.
    pub(crate) fn to_content(&self) -> Json {
        let mut content = self.bound.to_content();
        if !self.storage_keys.is_empty() {
            content["storage_keys"] = self.storage_keys.to_json();
        }
        content
    }

    /// Reads the content of the message, as [`BoundRecordKey::from_content`].
    /// When only what is remembered cannot be read, or is of a later version,
    /// the record key is good all the same.
    pub(crate) fn from_content(content: &Json) -> Option<Self> {
        Some(Self {
            bound: BoundRecordKey::from_content(content)?,
            storage_keys: StorageKeys::from_json(&content["storage_keys"]).unwrap_or_default(),
        })
    }
}

/// Why the secret [`RECORD_KEY_SECRET`] cannot be read, in the order of the
/// checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKeyError {
    /// Not a JSON object within the limits of canonical JSON, other fields,
    /// or a field of the wrong kind.
    Malformed,
    /// A later version of the format.
    UnsupportedVersion,
    /// `record_key` is not 32 bytes of strict base64url, or `master_key` is
    /// not 32 bytes of strict standard base64, both without padding.
    BadEncoding,
}

impl RecordKeyError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::UnsupportedVersion => "unsupported_version",
            Self::BadEncoding => "bad_encoding",
        }
    }
}

/// A cross-signing master key as Matrix writes it: standard base64 without
/// padding.
pub(crate) fn encode_master_key(master_key: &PublicKey) -> String {
    STANDARD_NO_PAD.encode(master_key)
}

/// Reads what [`encode_master_key`] writes, and no other spelling of it.
pub(crate) fn decode_master_key(text: &str) -> Option<PublicKey> {
    let key: PublicKey = STANDARD_NO_PAD.decode(text).ok()?.try_into().ok()?;
    (encode_master_key(&key) == text).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound() -> BoundRecordKey {
        BoundRecordKey {
            key: RecordKey::from_bytes(&[1; 32]),
            master_key: [0xfb; 32],
        }
    }

    #[test]
    fn the_secret_and_the_message_read_back() {
        let secret = bound().to_secret();
        assert_eq!(
            *secret,
            format!(
                r#"{{"master_key":"{}","record_key":"{}","v":1}}"#,
                "+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/s", "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE"
            )
        );
        assert_eq!(canonical_json::parse(&secret).unwrap().to_canonical().unwrap(), *secret);
        let read = [
            BoundRecordKey::read_secret(&secret).unwrap(),
            BoundRecordKey::from_content(&bound().to_content()).unwrap(),
        ];
        for read in read {
            assert_eq!(*read.key.to_bytes(), [1; 32]);
            assert_eq!(read.master_key, [0xfb; 32]);
        }
    }

    /// The secret is read strictly; a message may hold more, as every event.
    #[test]
    fn a_message_may_hold_other_fields() {
        let mut content = bound().to_content();
        content["note"] = json!("of a later app");
        assert!(BoundRecordKey::from_content(&content).is_some());
        assert_eq!(
            BoundRecordKey::read_secret(&content.to_string()).map(drop),
            Err(RecordKeyError::Malformed)
        );
        for (field, value) in [
            ("v", json!(2)),
            ("v", json!(1.0)),
            ("master_key", json!(null)),
            ("master_key", json!("+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/s=")),
            ("master_key", json!("-_v7-_v7-_v7-_v7-_v7-_v7-_v7-_v7-_v7-_v7-_s")),
            ("record_key", json!("AQEB")),
        ] {
            let mut content = bound().to_content();
            content[field] = value;
            assert!(BoundRecordKey::from_content(&content).is_none(), "{content}");
        }
        assert!(BoundRecordKey::from_content(&json!([])).is_none());
    }

    /// What a message says of recovery keys, and the record key whether or not
    /// that can be read: `contracts/testvectors/sealed/record-key.json`, whose
    /// record keys `tests/vectors.rs` goes through.
    #[test]
    fn messages_read_like_the_test_vectors() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/sealed/record-key.json"
        );
        let vectors: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut remembers = 0;
        for case in vectors["messages"].as_array().unwrap() {
            let read = HandOver::from_content(&case["content"]);
            assert_eq!(read.is_some(), case["result"] == "valid", "{}", case["id"]);
            let Some(read) = read else {
                continue;
            };
            let known = &case["remembered"]["keys"];
            assert_eq!(read.storage_keys.is_empty(), known.is_null(), "{}", case["id"]);
            // Without what it cannot read, and otherwise as it came.
            let mut written = case["content"].clone();
            let fields = written.as_object_mut().unwrap();
            fields.remove("note");
            if known.is_null() {
                fields.remove("storage_keys");
            } else {
                remembers += 1;
            }
            assert_eq!(read.to_content(), written, "{}", case["id"]);
        }
        assert_eq!(remembers, 1);
    }

    #[test]
    fn debug_shows_no_record_key() {
        let shown = format!("{:?}", bound());
        assert!(!shown.contains("AQEB") && !shown.contains("1, 1"), "{shown}");
    }
}
