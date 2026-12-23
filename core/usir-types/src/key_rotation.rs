// SPDX-License-Identifier: AGPL-3.0-only

//! The transition secret of a key rotation (C7 `identity.md`, "更换密钥的做法",
//! and `key-rotation-secret.schema.json`): its text, read strictly and
//! written canonically.
//!
//! From step 2 of a rotation to its end it is in secret storage, under the
//! key of the new recovery secret only. It holds the new rotation chain and
//! the private keys of the key backups from before the rotation, which are
//! used only to download them. Nothing but the implementations of
//! [`crate::CryptoGateway`] reads and writes it, the real client and the
//! fake: callers get the chain ([`crate::CryptoGateway::key_rotation_chain`]),
//! never the backup keys.
//!
//! [`StoredTransition::read`] does the first three steps of the reading order
//! of `identity.md`; the statements in the chain are checked by WP4
//! (`usir-security`, `own_chain.rs`).

use std::collections::BTreeSet;
use std::fmt;

use zeroize::Zeroizing;

use crate::canonical_json::{self, Object, Value};
use crate::{Result, UsirError};

/// The name of the transition secret in secret storage. The app never reads
/// or writes it itself: [`crate::crypto::is_secret_name`] refuses the name,
/// and `org.usir.secret_names` does not list it.
pub const KEY_ROTATION_SECRET: &str = "org.usir.key_rotation";

/// The most key backups a transition secret holds.
pub const MAX_ROTATED_BACKUPS: usize = 8;

/// The version of the format.
const VERSION: i64 = 1;
/// 32 bytes in unpadded base64.
const KEY_CHARS: usize = 43;

/// A key backup from before a rotation, with the private key that reads it.
#[derive(Clone, PartialEq, Eq)]
pub struct RotatedBackup {
    /// The version, as the server named it.
    pub version: String,
    /// The private key, 32 bytes in unpadded standard base64. Secret: wiped
    /// from memory when dropped, never shown by `Debug`.
    pub key: Zeroizing<String>,
}

impl fmt::Debug for RotatedBackup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RotatedBackup")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// Keeps the first entry of each version and the first
/// [`MAX_ROTATED_BACKUPS`] of these; also answers the versions that had to
/// go. So pass the newest first, and of two sources for one version the more
/// trusted one first.
pub fn newest_backups(backups: impl IntoIterator<Item = RotatedBackup>) -> (Vec<RotatedBackup>, Vec<String>) {
    let mut seen = BTreeSet::new();
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for backup in backups {
        if !seen.insert(backup.version.clone()) {
            continue;
        }
        if kept.len() < MAX_ROTATED_BACKUPS {
            kept.push(backup);
        } else {
            dropped.push(backup.version);
        }
    }
    (kept, dropped)
}

/// The content of a transition secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionSecret {
    chain: Value,
    backups: Vec<RotatedBackup>,
}

impl TransitionSecret {
    /// A transition secret of `chain`, the rotation statements from the root
    /// key to the new key, and `backups`, newest first
    /// ([`newest_backups`]).
    ///
    /// Fails with `InvalidInput` when `chain` is not an array of at least
    /// one item within the limits of canonical JSON. Fails with `Internal`
    /// for backups that the format does not take: the caller got them from
    /// the server and from its own store.
    pub fn new(chain: &Value, backups: Vec<RotatedBackup>) -> Result<Self> {
        if !chain.as_array().is_some_and(|items| !items.is_empty()) || !chain.is_canonical() {
            return Err(UsirError::invalid_input(
                "a rotation chain is a canonical JSON array of at least one statement",
            ));
        }
        let fits = |backup: &RotatedBackup| !backup.version.is_empty() && is_backup_key(&backup.key);
        if backups.len() > MAX_ROTATED_BACKUPS || !backups.iter().all(fits) {
            return Err(UsirError::internal(
                "the old key backups do not fit a transition secret",
            ));
        }
        Ok(Self {
            chain: chain.clone(),
            backups,
        })
    }

    /// Every rotation statement, oldest first: an array of at least one
    /// item, whose items are not checked.
    pub fn chain(&self) -> &Value {
        &self.chain
    }

    /// The key backups from before the rotation, newest first.
    pub fn backups(&self) -> &[RotatedBackup] {
        &self.backups
    }

    /// The same without its chain.
    pub fn into_backups(self) -> Vec<RotatedBackup> {
        self.backups
    }

    /// The text of the secret: canonical JSON, which
    /// [`StoredTransition::read`] reads back. The keys are written into the
    /// result only, which wipes itself.
    pub fn to_text(&self) -> Zeroizing<String> {
        let canonical = |value: &Value| value.to_canonical().expect("checked when it was made or read");
        let chain = canonical(&self.chain);
        let versions: Vec<String> = self
            .backups
            .iter()
            .map(|backup| canonical(&Value::from(backup.version.as_str())))
            .collect();
        let backup_bytes: usize = versions.iter().map(|version| version.len() + KEY_CHARS + 24).sum();
        // Large enough from the start: growing would leave copies behind.
        let mut text = Zeroizing::new(String::with_capacity(chain.len() + backup_bytes + 40));
        text.push_str("{\"backups\":[");
        for (i, (backup, version)) in self.backups.iter().zip(&versions).enumerate() {
            text.push_str(if i == 0 { "{\"key\":\"" } else { ",{\"key\":\"" });
            text.push_str(&backup.key);
            text.push_str("\",\"version\":");
            text.push_str(version);
            text.push('}');
        }
        text.push_str("],\"chain\":");
        text.push_str(&chain);
        text.push_str(",\"v\":1}");
        text
    }
}

/// What the text of a stored transition secret is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoredTransition {
    /// Not a transition secret: as good as none.
    Malformed,
    /// Of a later version, so written by a newer app: its content is not
    /// used, and it is neither rewritten nor deleted under its key.
    Newer,
    /// A transition secret; the statements in its chain are not checked.
    Read(TransitionSecret),
}

impl StoredTransition {
    /// Reads `text` in the order of `identity.md`: strict JSON of an object
    /// within the limits of canonical JSON, then a later version, then
    /// exactly the fields of version 1 with their values.
    pub fn read(text: &[u8]) -> Self {
        let parsed = std::str::from_utf8(text)
            .ok()
            .and_then(|text| canonical_json::parse(text).ok());
        let Some(Value::Object(mut object)) = parsed else {
            return Self::Malformed;
        };
        let version = object.remove("v");
        match version.as_ref().and_then(Value::as_integer) {
            Some(later) if later > VERSION => return Self::Newer,
            Some(VERSION) => {}
            _ => return Self::Malformed,
        }
        let (chain, backups) = (object.remove("chain"), object.remove("backups"));
        let (true, Some(chain), Some(Value::Array(backups))) = (object.is_empty(), chain, backups) else {
            return Self::Malformed;
        };
        if backups.len() > MAX_ROTATED_BACKUPS || !chain.as_array().is_some_and(|items| !items.is_empty()) {
            return Self::Malformed;
        }
        let backups: Option<Vec<RotatedBackup>> = backups.into_iter().map(read_backup).collect();
        match backups {
            Some(backups) => Self::Read(TransitionSecret { chain, backups }),
            None => Self::Malformed,
        }
    }
}

/// One item of `backups`: a version that is not empty and a private key,
/// with or without its padding, and nothing else.
fn read_backup(item: Value) -> Option<RotatedBackup> {
    let Value::Object(mut fields) = item else {
        return None;
    };
    let key = take_string(&mut fields, "key").map(Zeroizing::new);
    let version = take_string(&mut fields, "version")?;
    let mut key = key?;
    if key.len() == KEY_CHARS + 1 && key.ends_with('=') {
        key.truncate(KEY_CHARS);
    }
    (fields.is_empty() && !version.is_empty() && is_backup_key(&key)).then_some(RotatedBackup { version, key })
}

fn take_string(fields: &mut Object, name: &str) -> Option<String> {
    match fields.remove(name) {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// Whether `text` is 32 bytes in unpadded standard base64: 43 characters,
/// the last of which has its two unused bits clear.
fn is_backup_key(text: &str) -> bool {
    let standard = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/';
    match text.as_bytes() {
        [first @ .., last] if text.len() == KEY_CHARS => {
            first.iter().copied().all(standard) && b"AEIMQUYcgkosw048".contains(last)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "/xfUzusdVUBowUit7iAwMZxRPnRpxfa0St58aUqgo/o";

    fn backup(version: &str) -> RotatedBackup {
        RotatedBackup {
            version: version.to_owned(),
            key: Zeroizing::new(KEY.to_owned()),
        }
    }

    fn chain() -> Value {
        Value::Array(vec![Value::Integer(1)])
    }

    #[test]
    fn a_secret_is_written_canonically_and_read_back() {
        for versions in [&[][..], &["7"], &["7", "\"é\\ 1", "1"]] {
            let backups = versions.iter().map(|version| backup(version)).collect();
            let secret = TransitionSecret::new(&chain(), backups).unwrap();
            let text = secret.to_text();
            assert_eq!(canonical_json::parse(&text).unwrap().to_canonical().unwrap(), *text);
            assert_eq!(StoredTransition::read(text.as_bytes()), StoredTransition::Read(secret));
        }
    }

    #[test]
    fn only_a_chain_with_statements_makes_a_secret() {
        let deep = (0..canonical_json::MAX_DEPTH).fold(Value::Null, |inner, _| Value::Array(vec![inner]));
        for chain in [
            Value::Array(Vec::new()),
            Value::Object(Object::new()),
            Value::Null,
            Value::Array(vec![deep]),
        ] {
            let err = TransitionSecret::new(&chain, Vec::new()).unwrap_err();
            assert_eq!(err.kind, crate::ErrorKind::InvalidInput);
        }
        let mut bad = backup("1");
        bad.key.pop();
        assert!(TransitionSecret::new(&chain(), vec![bad]).is_err());
        assert!(TransitionSecret::new(&chain(), vec![backup("")]).is_err());
        let nine = (0..9).map(|n| backup(&n.to_string())).collect();
        assert!(TransitionSecret::new(&chain(), nine).is_err());
    }

    #[test]
    fn a_later_version_is_told_before_its_fields() {
        for text in [r#"{"v":2}"#, r#"{"v":9,"chain":1,"more":[]}"#] {
            assert_eq!(
                StoredTransition::read(text.as_bytes()),
                StoredTransition::Newer,
                "{text}"
            );
        }
        for text in [
            r#"{"v":0}"#,
            r#"{"v":"2"}"#,
            r#"{"v":1}"#,
            "[]",
            "",
            "{\"v\":2,\"v\":2}",
        ] {
            assert_eq!(
                StoredTransition::read(text.as_bytes()),
                StoredTransition::Malformed,
                "{text}"
            );
        }
        assert_eq!(StoredTransition::read(b"\xff"), StoredTransition::Malformed);
    }

    #[test]
    fn the_first_of_each_version_and_the_newest_eight_stay() {
        let mut other = backup("9");
        *other.key = KEY.replace("/xf", "Axf");
        let all = (1..=9).rev().map(|n| backup(&n.to_string()));
        let (kept, dropped) = newest_backups(all.chain([other, backup("0")]));
        let versions: Vec<&str> = kept.iter().map(|backup| backup.version.as_str()).collect();
        assert_eq!(versions, ["9", "8", "7", "6", "5", "4", "3", "2"]);
        assert_eq!(*kept[0].key, KEY);
        assert_eq!(dropped, ["1", "0"]);
    }

    #[test]
    fn debug_hides_the_keys() {
        let secret = TransitionSecret::new(&chain(), vec![backup("7")]).unwrap();
        let shown = format!("{secret:?}");
        assert!(shown.contains('7') && !shown.contains("xfUz"), "{shown}");
    }
}
