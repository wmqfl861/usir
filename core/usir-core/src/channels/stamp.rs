// SPDX-License-Identifier: AGPL-3.0-only

//! Which message of its sender's phone a message is, and whether it is a copy
//! of another one.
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
use usir_types::archive::MessageRecord;
use usir_types::{Archive, Result, RoomKeyId};

/// The field with the number.
pub(super) const NUMBER: &str = "org.usir.number";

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

/// A message that may be a copy of another one: only who has the room key can
/// write one, but a server that has seen it can send it around again.
pub(super) struct Suspect<'a> {
    message: &'a MessageRecord,
    stamp: String,
    says: Value,
}

impl<'a> Suspect<'a> {
    /// `None` for a message without a stamp, of which nobody can tell.
    pub(super) fn of(message: &'a MessageRecord) -> Option<Self> {
        Some(Self {
            message,
            stamp: message.marks().stamp?,
            says: said(message),
        })
    }

    /// Whether it is a copy of `other`, or of what was taken back there.
    pub(super) fn is_copy_of(&self, other: &MessageRecord) -> bool {
        other.event_id != self.message.event_id
            && other.marks().stamp.as_ref() == Some(&self.stamp)
            && is_proven(other)
            && (other.recalled_by().is_some() || said(other) == self.says)
    }

    /// Whether `archive` has what it is a copy of.
    pub(super) async fn is_copy_in(&self, archive: &dyn Archive) -> Result<bool> {
        let others = archive.messages_stamped(&self.message.conversation, &self.stamp);
        Ok(others.await?.iter().any(|other| self.is_copy_of(other)))
    }
}

/// What tells what a message said from everything else, without saying it.
pub(super) fn digest(said: &Value) -> String {
    b64::encode(&Sha256::digest(said.to_string()))
}

/// What the sender wrote, without the marks of this phone.
pub(super) fn said(message: &MessageRecord) -> Value {
    let mut message = message.clone();
    message.remove_marks();
    message.content
}

/// Whether this phone has `message` from a server itself, or from a backup
/// that nobody else can have written.
pub(super) fn is_proven(message: &MessageRecord) -> bool {
    !message.is_from_old_backup()
}

/// Whether a server has said itself where `message` is among the others. It has
/// not of an own one whose event has not come yet.
pub(super) fn is_placed(message: &MessageRecord) -> bool {
    message.event_id.is_some() && !message.marks().unplaced && is_proven(message)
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

    /// The server gives a message back as it likes to write it.
    #[test]
    fn a_digest_does_not_depend_on_the_order() {
        let digest = |json: &str| digest(&serde_json::from_str(json).unwrap());
        let one = digest(r#"{ "msgtype": "m.text", "body": "hi", "more": { "b": [1, 2], "a": null } }"#);
        assert_eq!(
            one,
            digest(r#"{"more":{"a":null,"b":[1,2]},"body":"\u0068i","msgtype":"m.text"}"#)
        );
        assert_ne!(
            one,
            digest(r#"{"more":{"a":null,"b":[2,1]},"body":"hi","msgtype":"m.text"}"#)
        );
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
