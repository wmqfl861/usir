// SPDX-License-Identifier: AGPL-3.0-only

//! The lines of a backup's archive as the rows of the archive on the phone,
//! and back (contracts/formats/backup.md, "存档").

use serde_json::Value as Json;
use usir_types::archive::{ArchiveRow, ConversationKind, ConversationRecord, MessageRecord};
use usir_types::{ConversationId, EventId, MessageId, RoomId, Timestamp, UserId};

use super::body::{JsonObject, LineKind};
use crate::b64;

/// The line for `row`.
pub fn to_line(row: ArchiveRow) -> (LineKind, JsonObject) {
    fn object<const N: usize>(fields: [(&str, Json); N]) -> JsonObject {
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect()
    }
    match row {
        ArchiveRow::Setting { key, value } => (LineKind::Setting, object([("key", key.into()), ("value", value)])),
        ArchiveRow::Record { module, key, value } => (
            LineKind::Record,
            object([
                ("module", module.into()),
                ("key", key.into()),
                ("value", b64::encode(&value).into()),
            ]),
        ),
        ArchiveRow::Conversation(record) => (
            LineKind::Conversation,
            object([
                ("id", record.id.as_str().into()),
                ("kind", kind_name(record.kind).into()),
                ("room_id", record.room_id.map_or(Json::Null, |id| id.as_str().into())),
                ("last_activity", record.last_activity.as_millis().into()),
                ("data", record.data),
            ]),
        ),
        ArchiveRow::Unread { conversation, count } => (
            LineKind::Unread,
            object([("conversation", conversation.as_str().into()), ("count", count.into())]),
        ),
        ArchiveRow::Message(record) => (
            LineKind::Message,
            object([
                ("conversation", record.conversation.as_str().into()),
                ("id", record.id.as_str().into()),
                ("sender", record.sender.as_str().into()),
                ("timestamp", record.timestamp.as_millis().into()),
                ("event_id", record.event_id.map_or(Json::Null, |id| id.as_str().into())),
                ("content", record.content),
            ]),
        ),
    }
}

/// Whether `row` goes into an archive that is only to be read: conversations
/// and messages, and of the records those of the communities and of the people
/// who wrote there. What a channel, its community and these people are called
/// stands nowhere else.
pub(super) fn is_to_be_read(row: &ArchiveRow) -> bool {
    match row {
        ArchiveRow::Conversation(_) | ArchiveRow::Message(_) => true,
        ArchiveRow::Record { module, key, .. } => {
            let names = ["space/", "person/"];
            module == "community" && names.iter().any(|prefix| key.starts_with(prefix))
        }
        ArchiveRow::Setting { .. } | ArchiveRow::Unread { .. } => false,
    }
}

/// The row on a line. `None` when a field is missing or of another kind;
/// fields that this version does not know do not matter.
pub fn from_line(kind: LineKind, line: JsonObject) -> Option<ArchiveRow> {
    let mut line = Line(line);
    Some(match kind {
        LineKind::Setting => ArchiveRow::Setting {
            key: line.text("key")?,
            value: line.0.remove("value")?,
        },
        LineKind::Record => ArchiveRow::Record {
            module: line.text("module")?,
            key: line.text("key")?,
            value: b64::decode(&line.text("value")?)?,
        },
        LineKind::Conversation => ArchiveRow::Conversation(ConversationRecord {
            id: ConversationId::new(line.text("id")?),
            kind: kind_of(&line.text("kind")?)?,
            room_id: line.text_or_null("room_id")?.map(RoomId::new),
            last_activity: line.time("last_activity")?,
            data: line.0.remove("data")?,
        }),
        LineKind::Unread => ArchiveRow::Unread {
            conversation: ConversationId::new(line.text("conversation")?),
            count: line.0.get("count")?.as_u64()?.try_into().ok()?,
        },
        LineKind::Message => ArchiveRow::Message(MessageRecord {
            conversation: ConversationId::new(line.text("conversation")?),
            id: MessageId::new(line.text("id")?),
            sender: UserId::new(line.text("sender")?),
            timestamp: line.time("timestamp")?,
            event_id: line.text_or_null("event_id")?.map(EventId::new),
            content: line.0.remove("content")?,
        }),
    })
}

fn kind_name(kind: ConversationKind) -> &'static str {
    match kind {
        ConversationKind::Channel => "channel",
        ConversationKind::Direct => "direct",
    }
}

fn kind_of(name: &str) -> Option<ConversationKind> {
    [ConversationKind::Channel, ConversationKind::Direct]
        .into_iter()
        .find(|kind| kind_name(*kind) == name)
}

/// A line whose fields are taken out one by one.
pub(super) struct Line(pub(super) JsonObject);

impl Line {
    pub(super) fn text(&mut self, field: &str) -> Option<String> {
        match self.0.remove(field)? {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// A text that may be `null` or missing.
    pub(super) fn text_or_null(&mut self, field: &str) -> Option<Option<String>> {
        match self.0.remove(field) {
            None | Some(Json::Null) => Some(None),
            Some(Json::String(text)) => Some(Some(text)),
            Some(_) => None,
        }
    }

    fn time(&self, field: &str) -> Option<Timestamp> {
        let time = Timestamp::from_millis(self.0.get(field)?.as_i64()?);
        time.has_date().then_some(time)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn conversation() -> ConversationRecord {
        ConversationRecord {
            id: ConversationId::new("dm-1"),
            kind: ConversationKind::Direct,
            room_id: Some(RoomId::new("!room:hs1.usir.test")),
            last_activity: Timestamp::from_millis(1_797_940_000_000),
            data: json!({ "peer": "@kaaa:hs1.usir.test" }),
        }
    }

    fn message() -> MessageRecord {
        MessageRecord {
            conversation: ConversationId::new("dm-1"),
            id: MessageId::new("01"),
            sender: UserId::new("@kaaa:hs1.usir.test"),
            timestamp: Timestamp::from_millis(-5),
            event_id: None,
            content: json!({ "body": "hello", "n": 0.1 }),
        }
    }

    fn rows() -> Vec<ArchiveRow> {
        vec![
            ArchiveRow::Setting {
                key: "privacy.never_use_server".to_owned(),
                value: json!(true),
            },
            ArchiveRow::Record {
                module: "dm".to_owned(),
                key: "known/@kaaa:hs1.usir.test".to_owned(),
                value: vec![0xfb, 0xff],
            },
            ArchiveRow::Conversation(conversation()),
            ArchiveRow::Conversation(ConversationRecord {
                id: ConversationId::new("channel"),
                kind: ConversationKind::Channel,
                room_id: None,
                ..conversation()
            }),
            ArchiveRow::Unread {
                conversation: ConversationId::new("channel"),
                count: u32::MAX,
            },
            ArchiveRow::Message(message()),
            ArchiveRow::Message(MessageRecord {
                event_id: Some(EventId::new("$event")),
                ..message()
            }),
        ]
    }

    #[test]
    fn rows_read_back() {
        for row in rows() {
            let (kind, line) = to_line(row.clone());
            assert_eq!(from_line(kind, line), Some(row));
        }
    }

    /// The fields are named and written as the archive's own types are.
    #[test]
    fn lines_are_written_as_the_types_of_the_archive() {
        for row in rows() {
            let (_, line) = to_line(row.clone());
            let own = match row {
                ArchiveRow::Conversation(record) => serde_json::to_value(record).unwrap(),
                ArchiveRow::Message(record) => serde_json::to_value(record).unwrap(),
                _ => continue,
            };
            assert_eq!(Json::Object(line), own);
        }
        let (_, line) = to_line(rows().remove(1));
        assert_eq!(
            Json::Object(line),
            json!({ "module": "dm", "key": "known/@kaaa:hs1.usir.test", "value": "-_8" })
        );
    }

    #[test]
    fn a_line_with_a_field_that_is_not_right_is_no_row() {
        let last_date = Timestamp::LAST_DATE.as_millis();
        let changed = |row: usize, field: &str, value: Json| {
            let (kind, mut line) = to_line(rows().remove(row));
            line.insert(field.to_owned(), value);
            from_line(kind, line)
        };
        for (row, field, value) in [
            (0, "key", json!(1)),
            (1, "value", json!("-_8=")),
            (1, "value", json!("+/8")),
            (1, "module", json!(null)),
            (2, "kind", json!("group")),
            (2, "room_id", json!(1)),
            (2, "last_activity", json!("1")),
            (2, "last_activity", json!(1.5)),
            (2, "last_activity", json!(-last_date - 1)),
            (4, "count", json!(-1)),
            (4, "count", json!(u64::from(u32::MAX) + 1)),
            (5, "timestamp", json!(1e30)),
            (5, "timestamp", json!(last_date + 1)),
            (5, "event_id", json!({})),
        ] {
            assert_eq!(changed(row, field, value.clone()), None, "{field} {value}");
        }
        for (row, field) in [(0, "value"), (2, "data"), (5, "content"), (5, "sender"), (5, "id")] {
            let (kind, mut line) = to_line(rows().remove(row));
            line.remove(field);
            assert_eq!(from_line(kind, line), None, "{field}");
        }
        for last in [-last_date, last_date] {
            assert!(changed(5, "timestamp", json!(last)).is_some(), "{last}");
        }
        // One that a later version adds.
        assert_eq!(changed(5, "edited", json!(true)), Some(rows().remove(5)));
        // The IDs of the room and the event may be missing.
        let (kind, mut line) = to_line(ArchiveRow::Message(message()));
        line.remove("event_id");
        assert_eq!(from_line(kind, line), Some(ArchiveRow::Message(message())));
    }
}
