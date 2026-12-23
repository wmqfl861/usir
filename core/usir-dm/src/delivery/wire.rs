// SPDX-License-Identifier: AGPL-3.0-only

//! The delivery fields on the wire: `Msg` frames, the room event
//! `org.usir.dm.msg` and the to-device receipt `org.usir.dm.ack` (C4, C5).

use serde_json::{Map, Value, json};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{DeviceId, EventId, MessageId, Result, RoomId, UsirError};

use super::seqs::ack_is_valid;
use super::{DM_KEY, MSG, Outgoing};
use crate::frame::{Ack, Gap, Msg, MsgKind};

/// Integers in JSON stay below 2^53.
pub(crate) const MAX_JSON_INT: u64 = (1 << 53) - 1;

/// The version of the delivery fields and of the receipt.
const FIELDS_VERSION: u64 = 1;

/// How many levels of objects and arrays the content of a message has at
/// most, itself included; those of C4 have five. Whatever reads JSON stops at
/// some depth, and the archive and its backups put the content a few levels
/// down: without a limit here a peer could write what the phone keeps but a
/// backup cannot give back.
const MAX_CONTENT_DEPTH: usize = 16;

/// How the names begin that serde_json keeps for itself. It takes an object
/// whose first field has such a name for something else than an object: with
/// `raw_value`, which the Matrix SDK turns on, for the JSON in the string
/// after it, whose nesting it counts anew. Writing puts such a field first.
const PARSER_MARK: &str = "$serde_json::private::";

/// A message of the peer, from a `Msg` frame or a room event.
#[derive(Clone, Debug, PartialEq)]
pub struct IncomingMsg {
    /// Its ID.
    pub id: MessageId,
    /// The peer's epoch.
    pub epoch: u64,
    /// Its sequence number in that epoch.
    pub seq: u64,
    /// The peer's clock.
    pub clock: u64,
    /// The content without the delivery fields.
    pub content: Map<String, Value>,
    /// The quoted message.
    pub reply_to: Option<MessageId>,
    /// The room event, when it came through the server.
    pub event_id: Option<EventId>,
    /// The peer's device that sent it, when known: the other end of the
    /// channel, or the device that encrypted the room event.
    pub device: Option<DeviceId>,
}

impl IncomingMsg {
    /// Reads a `Msg` frame from the channel to the peer's `device`.
    pub fn from_frame(msg: &Msg, device: &DeviceId) -> Result<Self> {
        let content: Value =
            serde_json::from_slice(&msg.body).map_err(|_| UsirError::invalid_input("Msg body is not JSON"))?;
        let Value::Object(content) = content else {
            return Err(UsirError::invalid_input("Msg body is not a JSON object"));
        };
        let reply_to = (!msg.reply_to.is_empty()).then(|| MessageId::new(msg.reply_to.clone()));
        Self::checked(
            MessageId::new(msg.message_id.clone()),
            msg.epoch,
            msg.seq,
            msg.clock,
            content,
            reply_to,
            None,
            Some(device.clone()),
        )
    }

    /// Reads a [`MSG`] event from the timeline of the direct-chat room.
    ///
    /// Refuses one that did not come encrypted: the server may have written
    /// it itself. For the caller to check: that the event is the peer's, and
    /// that the registered identity of the peer vouches for
    /// [`device`](Self::device), because the server can also add a device to
    /// the peer's account and encrypt with that.
    pub fn from_room_event(event: &RoomEvent) -> Result<Self> {
        let EventEncryption::Decrypted { sender_device, .. } = &event.encryption else {
            return Err(UsirError::invalid_input("the room event did not come encrypted"));
        };
        if event.event_type != MSG || event.state_key.is_some() {
            return Err(UsirError::invalid_input("not a direct-chat message"));
        }
        let Value::Object(mut content) = event.content.clone() else {
            return Err(UsirError::invalid_input("room event content is not an object"));
        };
        let Some(Value::Object(fields)) = content.remove(DM_KEY) else {
            return Err(UsirError::invalid_input("not a direct-chat message"));
        };
        if fields
            .get("v")
            .and_then(Value::as_u64)
            .is_none_or(|v| v < FIELDS_VERSION)
        {
            return Err(UsirError::invalid_input("delivery fields without a version"));
        }
        let number = |key: &str| fields.get(key).and_then(Value::as_u64);
        let (Some(seq), Some(epoch), Some(clock)) = (number("seq"), number("epoch"), number("clock")) else {
            return Err(UsirError::invalid_input("delivery fields missing"));
        };
        let Some(id) = fields.get("id").and_then(Value::as_str) else {
            return Err(UsirError::invalid_input("message ID missing"));
        };
        let reply_to = match fields.get("reply_to") {
            None => None,
            Some(Value::String(id)) => Some(MessageId::new(id.clone())),
            Some(_) => return Err(UsirError::invalid_input("reply_to is not a string")),
        };
        Self::checked(
            MessageId::new(id),
            epoch,
            seq,
            clock,
            content,
            reply_to,
            Some(event.event_id.clone()),
            sender_device.clone(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn checked(
        id: MessageId,
        epoch: u64,
        seq: u64,
        clock: u64,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
        event_id: Option<EventId>,
        device: Option<DeviceId>,
    ) -> Result<Self> {
        if !is_uuid_v7(id.as_str()) {
            return Err(UsirError::invalid_input("message IDs are lowercase UUIDs version 7"));
        }
        check_reply_to(reply_to.as_ref())?;
        if seq == 0 || seq > MAX_JSON_INT || epoch > MAX_JSON_INT || clock > MAX_JSON_INT {
            return Err(UsirError::invalid_input("seq, epoch or clock out of range"));
        }
        check_content(&content)?;
        Ok(Self {
            id,
            epoch,
            seq,
            clock,
            content,
            reply_to,
            event_id,
            device,
        })
    }
}

/// Whether `text` is a lowercase hyphenated UUID version 7.
pub(crate) fn is_uuid_v7(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            14 => *b == b'7',
            19 => matches!(b, b'8' | b'9' | b'a' | b'b'),
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(b),
        })
}

pub(crate) fn check_reply_to(reply_to: Option<&MessageId>) -> Result<()> {
    if reply_to.is_some_and(|id| !is_uuid_v7(id.as_str())) {
        return Err(UsirError::invalid_input("reply_to is not a message ID"));
    }
    Ok(())
}

/// A Matrix message content of C4, without delivery fields.
pub(crate) fn check_content(content: &Map<String, Value>) -> Result<()> {
    let msgtype = content.get("msgtype").and_then(Value::as_str);
    if !matches!(msgtype, Some("m.text" | "m.image" | "m.audio" | "m.file" | "m.video")) {
        return Err(UsirError::invalid_input("msgtype is not one of C4"));
    }
    if !content.get("body").is_some_and(Value::is_string) {
        return Err(UsirError::invalid_input("body is not a string"));
    }
    if content.contains_key(DM_KEY) {
        return Err(UsirError::invalid_input("the content already has delivery fields"));
    }
    if !are_plain(content, MAX_CONTENT_DEPTH - 1) {
        return Err(UsirError::invalid_input("the content cannot be stored"));
    }
    Ok(())
}

/// Whether `fields` have at most `levels` levels of objects and arrays, and
/// read the same once they were written.
fn are_plain(fields: &Map<String, Value>, levels: usize) -> bool {
    let mut fields = fields.iter();
    fields.all(|(key, value)| !key.starts_with(PARSER_MARK) && is_plain(value, levels))
}

fn is_plain(value: &Value, levels: usize) -> bool {
    match value {
        Value::Object(fields) => levels > 0 && are_plain(fields, levels - 1),
        Value::Array(items) => levels > 0 && items.iter().all(|item| is_plain(item, levels - 1)),
        _ => true,
    }
}

fn kind_of(content: &Map<String, Value>) -> MsgKind {
    match content.get("msgtype").and_then(Value::as_str) {
        Some("m.text") => MsgKind::Text,
        Some("m.image") => MsgKind::Image,
        Some("m.audio") => MsgKind::Audio,
        Some("m.file") => MsgKind::File,
        Some("m.video") => MsgKind::Video,
        _ => MsgKind::Unspecified,
    }
}

/// The value of [`DM_KEY`].
pub(crate) fn dm_fields(id: &MessageId, epoch: u64, seq: u64, clock: u64, reply_to: Option<&MessageId>) -> Value {
    let mut fields = json!({ "v": FIELDS_VERSION, "id": id, "seq": seq, "epoch": epoch, "clock": clock });
    if let Some(reply_to) = reply_to {
        fields["reply_to"] = json!(reply_to);
    }
    fields
}

/// The content of the room event `org.usir.dm.msg` with the current
/// assignment of the message.
pub(crate) fn room_content(message: &Outgoing) -> Value {
    let mut content = message.content.clone();
    content.insert(
        DM_KEY.to_owned(),
        dm_fields(
            &message.id,
            message.epoch,
            message.seq,
            message.clock,
            message.reply_to.as_ref(),
        ),
    );
    Value::Object(content)
}

/// The `Msg` frame with the current assignment of the message.
pub(crate) fn msg_frame(message: &Outgoing) -> Msg {
    Msg {
        message_id: message.id.to_string(),
        seq: message.seq,
        epoch: message.epoch,
        clock: message.clock,
        kind: kind_of(&message.content) as i32,
        body: serde_json::to_vec(&message.content).expect("JSON serializes"),
        reply_to: message.reply_to.as_ref().map(ToString::to_string).unwrap_or_default(),
    }
}

/// The content of the to-device message `org.usir.dm.ack` about the direct
/// chat `room_id`.
pub fn ack_content(room_id: &RoomId, ack: &Ack) -> Value {
    json!({
        "v": FIELDS_VERSION,
        "room_id": room_id,
        "epoch": ack.epoch,
        "acked_seq": ack.acked_seq,
        "gaps": ack.gaps.iter().map(|gap| json!({ "first": gap.first, "last": gap.last })).collect::<Vec<_>>(),
        "max_seq": ack.max_seq,
    })
}

/// Reads the content of an `org.usir.dm.ack` to-device message about the
/// direct chat `room_id`. Fails with `USIR_CLIENT_INVALID_INPUT` for another
/// room or a malformed receipt.
pub fn ack_from_content(room_id: &RoomId, content: &Value) -> Result<Ack> {
    let invalid = || UsirError::invalid_input("not an org.usir.dm.ack for this room");
    if content.get("room_id").and_then(Value::as_str) != Some(room_id.as_str())
        || content
            .get("v")
            .and_then(Value::as_u64)
            .is_none_or(|v| v < FIELDS_VERSION)
    {
        return Err(invalid());
    }
    let number = |key: &str| content.get(key).and_then(Value::as_u64).ok_or_else(invalid);
    let gaps = content
        .get("gaps")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?
        .iter()
        .map(|gap| {
            let first = gap.get("first").and_then(Value::as_u64).ok_or_else(invalid)?;
            let last = gap.get("last").and_then(Value::as_u64).ok_or_else(invalid)?;
            Ok(Gap { first, last })
        })
        .collect::<Result<Vec<_>>>()?;
    let ack = Ack {
        epoch: number("epoch")?,
        acked_seq: number("acked_seq")?,
        gaps,
        max_seq: number("max_seq")?,
    };
    if ack_is_valid(&ack) { Ok(ack) } else { Err(invalid()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    use usir_types::{Timestamp, UserId};

    const ID: &str = "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e";

    /// A message of Alice as her phone encrypted it.
    fn room_event(content: Value) -> RoomEvent {
        RoomEvent {
            room_id: RoomId::new("!dm:example.org"),
            event_id: EventId::new("$event"),
            sender: UserId::new("@alice:example.org"),
            event_type: MSG.to_owned(),
            state_key: None,
            origin_server_ts: Timestamp::from_millis(1_797_465_600_000),
            content,
            encryption: EventEncryption::Decrypted {
                sender_device: Some(DeviceId::new("ALICEPHONE")),
                sender_master_key: None,
            },
            replaces: None,
        }
    }

    #[test]
    fn message_ids_are_uuid_v7() {
        assert!(is_uuid_v7(ID));
        assert!(!is_uuid_v7(&ID.to_uppercase()));
        assert!(!is_uuid_v7("019b2a4e-7c1d-4a3b-9f2e-5d4c3b2a1f0e"), "version 4");
        assert!(!is_uuid_v7("019b2a4e-7c1d-7a3b-cf2e-5d4c3b2a1f0e"), "wrong variant");
        assert!(!is_uuid_v7("019b2a4e7c1d7a3b9f2e5d4c3b2a1f0e"), "no hyphens");
    }

    fn contract_example() -> RoomEvent {
        room_event(json!({
            "msgtype": "m.text",
            "body": "你好",
            "org.usir.dm": { "v": 1, "id": ID, "seq": 1, "epoch": 0, "clock": 1_797_465_600_000_u64 }
        }))
    }

    #[test]
    fn the_contract_example_reads() {
        let msg = IncomingMsg::from_room_event(&contract_example()).unwrap();
        assert_eq!(msg.device, Some(DeviceId::new("ALICEPHONE")));
        assert_eq!(msg.id.as_str(), ID);
        assert_eq!((msg.epoch, msg.seq, msg.clock), (0, 1, 1_797_465_600_000));
        assert_eq!(msg.content.get("body"), Some(&json!("你好")));
        assert!(!msg.content.contains_key(DM_KEY));
        assert_eq!(msg.event_id, Some(EventId::new("$event")));
    }

    #[test]
    fn what_the_server_can_write_itself_is_no_message() {
        let example = contract_example();
        let with = |change: fn(&mut RoomEvent)| {
            let mut event = example.clone();
            change(&mut event);
            event
        };
        for (event, why) in [
            (with(|event| event.encryption = EventEncryption::Plain), "not encrypted"),
            (
                with(|event| {
                    event.encryption = EventEncryption::Plain;
                    event.state_key = Some(String::new());
                }),
                "a state event",
            ),
            (with(|event| event.state_key = Some(String::new())), "never encrypted"),
            (
                with(|event| event.encryption = EventEncryption::UnableToDecrypt),
                "nobody could read it",
            ),
            (
                with(|event| event.event_type = "m.room.message".to_owned()),
                "another type",
            ),
        ] {
            assert!(IncomingMsg::from_room_event(&event).is_err(), "{why}");
        }
    }

    #[test]
    fn malformed_room_events_are_refused() {
        let with = |fields: Value| json!({ "msgtype": "m.text", "body": "x", "org.usir.dm": fields });
        for (content, why) in [
            (json!({ "msgtype": "m.text", "body": "x" }), "no delivery fields"),
            (
                with(json!({ "id": ID, "seq": 1, "epoch": 0, "clock": 1 })),
                "no version",
            ),
            (
                with(json!({ "v": 1, "id": ID, "seq": 0, "epoch": 0, "clock": 1 })),
                "seq zero",
            ),
            (with(json!({ "v": 1, "id": ID, "seq": 1, "epoch": 0 })), "no clock"),
            (
                with(json!({ "v": 1, "id": "nope", "seq": 1, "epoch": 0, "clock": 1 })),
                "bad id",
            ),
            (
                with(json!({ "v": 1, "id": ID, "seq": 1, "epoch": 0, "clock": 1, "reply_to": 5 })),
                "bad reply",
            ),
            (
                with(json!({ "v": 1, "id": ID, "seq": 1, "epoch": 1_u64 << 60, "clock": 1 })),
                "huge epoch",
            ),
            (
                json!({ "msgtype": "m.location", "body": "x", "org.usir.dm": { "v": 1, "id": ID, "seq": 1, "epoch": 0, "clock": 1 } }),
                "msgtype",
            ),
        ] {
            assert!(IncomingMsg::from_room_event(&room_event(content)).is_err(), "{why}");
        }
    }

    #[test]
    fn content_that_nests_too_deep_is_no_message() {
        // One level is the content itself.
        let cases = [(15, true), (16, false), (125, false)];
        for (inner, (levels, taken)) in [0, 1].into_iter().flat_map(|inner| cases.map(|case| (inner, case))) {
            let mut nested = json!(1);
            for level in 0..levels {
                nested = if level % 2 == inner {
                    json!([nested])
                } else {
                    json!({ "x": nested })
                };
            }
            let mut event = contract_example();
            event.content["extra"] = nested.clone();
            assert_eq!(
                IncomingMsg::from_room_event(&event).is_ok(),
                taken,
                "{levels} in an event"
            );

            let content = json!({ "msgtype": "m.text", "body": "x", "extra": nested });
            let msg = Msg {
                message_id: ID.to_owned(),
                seq: 1,
                epoch: 1,
                clock: 1,
                kind: MsgKind::Text as i32,
                body: serde_json::to_vec(&content).unwrap(),
                reply_to: String::new(),
            };
            let read = IncomingMsg::from_frame(&msg, &DeviceId::new("ALICEPHONE"));
            assert_eq!(read.is_ok(), taken, "{levels} in a frame");
            assert_eq!(
                check_content(content.as_object().unwrap()).is_ok(),
                taken,
                "{levels} sent"
            );
        }
    }

    #[test]
    fn content_that_reads_differently_once_it_was_written_is_no_message() {
        let mark = format!("{PARSER_MARK}RawValue");
        let deep = "[".repeat(100) + &"]".repeat(100);
        let extras = [
            format!(r#"{{ "{mark}": "{deep}" }}"#),
            format!(r#"{{ "a": 1, "{mark}": "{deep}" }}"#),
            format!(r#"[{{ "a": 1, "{mark}": "not JSON" }}]"#),
            format!(r#"1, "{mark}": "{deep}""#),
        ];
        for extra in extras {
            let text = format!(r#"{{ "msgtype": "m.text", "body": "x", "extra": {extra} }}"#);
            let content: Map<String, Value> = serde_json::from_str(&text).unwrap();
            assert!(check_content(&content).is_err(), "{extra}");
            let mut event = contract_example();
            event.content.as_object_mut().unwrap().extend(content);
            assert!(IncomingMsg::from_room_event(&event).is_err(), "{extra}");
            let msg = Msg {
                message_id: ID.to_owned(),
                seq: 1,
                epoch: 1,
                clock: 1,
                kind: MsgKind::Text as i32,
                body: text.into_bytes(),
                reply_to: String::new(),
            };
            let read = IncomingMsg::from_frame(&msg, &DeviceId::new("ALICEPHONE"));
            assert!(read.is_err(), "{extra}");
        }
    }

    #[test]
    fn receipts_round_trip_through_the_server() {
        let room = RoomId::new("!dm:example.org");
        let ack = Ack {
            epoch: 3,
            acked_seq: 41,
            gaps: vec![Gap { first: 43, last: 44 }],
            max_seq: 45,
        };
        let content = ack_content(&room, &ack);
        assert_eq!(ack_from_content(&room, &content).unwrap(), ack);
        assert!(ack_from_content(&RoomId::new("!other:example.org"), &content).is_err());
        let mut broken = content.clone();
        broken["max_seq"] = json!(42);
        assert!(ack_from_content(&room, &broken).is_err(), "a gap reaches the maximum");
    }
}
