// SPDX-License-Identifier: AGPL-3.0-only

//! Which message of its sender's phone a message is.
//!
//! The app numbers its messages in the channels
//! (`field.org.usir.number.schema.json`). In an encrypted one that number is
//! what tells a message from its copies: a server can send the same encrypted
//! message around once more as another event, and it opens again.
//!
//! Whose number it is goes by the key of the message and not by the account or
//! the phone that the server names: only the phone that made the key can write
//! something with it.

use serde_json::Value;
use sha2::{Digest, Sha256};
use usir_security::b64;
use usir_types::RoomKeyId;

/// The field with the number.
const NUMBER: &str = "org.usir.number";

/// How many bytes of the hash make a stamp. Two messages with the same one are
/// still compared.
const LENGTH: usize = 8;

/// What stands for the message that was encrypted with `key` and says
/// `content`, and is the same for each copy of it. `None` for a message
/// without a number, such as one of another app.
pub(super) fn stamp(key: &RoomKeyId, content: &Value) -> Option<String> {
    let number = content.get(NUMBER)?;
    let part = |name| number.get(name).and_then(Value::as_u64);
    let (Some(1..), Some(epoch), Some(seq @ 1..)) = (part("v"), part("epoch"), part("seq")) else {
        return None;
    };
    let hash = Sha256::new()
        .chain_update(epoch.to_be_bytes())
        .chain_update(seq.to_be_bytes())
        .chain_update(key.as_str())
        .finalize();
    Some(b64::encode(&hash[..LENGTH]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn stamped(key: &str, number: Value) -> Option<String> {
        stamp(&RoomKeyId::new(key), &json!({ "body": "hi", NUMBER: number }))
    }

    /// It is in the archives and backup files of the users.
    #[test]
    fn a_stamp_is_the_same_for_ever() {
        let first = stamped("key", json!({ "v": 1, "epoch": 2, "seq": 3 }));
        assert_eq!(first.as_deref(), Some("eVydikxfoSc"));
        // What a later version adds changes nothing.
        assert_eq!(
            stamped("key", json!({ "v": 2, "epoch": 2, "seq": 3, "more": 4 })),
            first
        );
        for other in [
            stamped("other", json!({ "v": 1, "epoch": 2, "seq": 3 })),
            stamped("key", json!({ "v": 1, "epoch": 3, "seq": 3 })),
            stamped("key", json!({ "v": 1, "epoch": 2, "seq": 4 })),
            stamped("key", json!({ "v": 1, "epoch": 3, "seq": 2 })),
        ] {
            assert!(other.is_some() && other != first);
        }
    }

    #[test]
    fn a_message_without_a_number_has_none() {
        assert_eq!(stamp(&RoomKeyId::new("key"), &json!({ "body": "hi" })), None);
        for number in [
            json!(null),
            json!(7),
            json!({ "epoch": 2, "seq": 3 }),
            json!({ "v": 0, "epoch": 2, "seq": 3 }),
            json!({ "v": 1, "epoch": 2 }),
            json!({ "v": 1, "epoch": 2, "seq": 0 }),
            json!({ "v": 1, "epoch": -2, "seq": 3 }),
            json!({ "v": 1, "epoch": 2, "seq": "3" }),
        ] {
            assert_eq!(stamped("key", number.clone()), None, "{number}");
        }
    }
}
