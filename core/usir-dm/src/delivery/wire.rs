// SPDX-License-Identifier: AGPL-3.0-only

//! The delivery fields on the wire: `Msg` and `Recall` frames, the room event
//! `org.usir.dm.msg` and the to-device messages `org.usir.dm.ack` and
//! `org.usir.dm.recall` (C4, C5).

use serde_json::{Map, Value, json};
use usir_types::archive::MessageRecord;
use usir_types::content::{without_open_places, without_places};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{DeviceId, EventId, MessageId, Result, RoomId, UsirError};

use super::outgoing::Message;
use super::seqs::ack_is_valid;
use super::{DM_KEY, MSG};
use crate::frame::{Ack, Gap, Msg, MsgKind, Recall};

/// Integers in JSON stay below 2^53.
pub(crate) const MAX_JSON_INT: u64 = (1 << 53) - 1;

/// The version of the delivery fields, of the receipt and of the recall.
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
    /// Whether the archive has this as `kept`, but for where on a server its
    /// files are, and for what only this phone notes about it.
    pub(crate) fn says_the_same(&self, kept: &MessageRecord) -> bool {
        let without_the_rest = |content: &Value| {
            let content = without_places(content.as_object()?.clone());
            let mut message = MessageRecord {
                content: Value::Object(content),
                ..kept.clone()
            };
            message.remove_marks();
            Some(message.content)
        };
        without_the_rest(&self.archived()) == without_the_rest(&kept.content)
    }

    /// Its content as the archive has it.
    pub(crate) fn archived(&self) -> Value {
        let fields = dm_fields(&self.id, self.clock, self.reply_to.as_ref());
        with_fields(self.content.clone(), fields)
    }

    /// `kept`, with its files where this copy says that a server has them;
    /// `None` when this is none of it, or says nothing new.
    pub(crate) fn with_its_places(&self, kept: &MessageRecord) -> Option<MessageRecord> {
        if !self.says_the_same(kept) {
            return None;
        }
        let mut without_marks = kept.clone();
        without_marks.remove_marks();
        let mut message = MessageRecord {
            content: self.archived(),
            ..kept.clone()
        };
        // Those that the sender made up.
        message.remove_marks();
        for (key, mark) in kept.content.as_object()? {
            if without_marks.content.get(key).is_none() {
                message.content[key] = mark.clone();
            }
        }
        (message != *kept).then_some(message)
    }

    /// Reads a `Msg` frame from the channel to the peer's `device`. The files
    /// of that come over the channel too. An address on a server in there
    /// could only have this phone ask for something there, in a chat that may
    /// be meant to keep off all servers.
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
            without_places(content),
            reply_to,
            None,
            Some(device.clone()),
        )
    }

    /// Reads a [`MSG`] event from the timeline of the direct-chat room.
    ///
    /// Refuses one that did not come encrypted: the server may have written
    /// it itself. Files that are not encrypted do not count either: the
    /// server could read and change them. For the caller to check: that the event is the peer's, and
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
            without_open_places(content),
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
        check_id_and_numbers(&id, epoch, seq, clock)?;
        check_reply_to(reply_to.as_ref())?;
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

/// Whether `event`, as the server shows it now, is a copy of a message that
/// the archive has: what the user sees, from the same account and under the
/// same ID. How it came is not kept, so the numbers are not looked at, and
/// neither is where on the server its files are: each copy has its own.
///
/// Before the phone gives the key of a message to anybody it makes sure with
/// this that the key opens that message. The server could answer with
/// another one instead, such as one of the user's own.
pub fn is_copy(event: &RoomEvent, message: &MessageRecord) -> bool {
    let Ok(msg) = IncomingMsg::from_room_event(event) else {
        return false;
    };
    event.sender == message.sender && msg.says_the_same(message)
}

/// The peer took one of its messages back: from a `Recall` frame or a
/// to-device message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingRecall {
    /// The message.
    pub id: MessageId,
    /// The peer's epoch.
    pub epoch: u64,
    /// The recall's own sequence number in that epoch.
    pub seq: u64,
    /// The clock of the message.
    pub clock: u64,
    /// The sequence number of the message in that epoch, if it has one.
    pub message_seq: Option<u64>,
    /// The peer's device that sent it.
    pub device: DeviceId,
}

impl IncomingRecall {
    /// Reads a `Recall` frame from the channel to the peer's `device`.
    pub fn from_frame(recall: &Recall, device: &DeviceId) -> Result<Self> {
        Self {
            id: MessageId::new(recall.message_id.clone()),
            epoch: recall.epoch,
            seq: recall.seq,
            clock: recall.clock,
            message_seq: (recall.message_seq != 0).then_some(recall.message_seq),
            device: device.clone(),
        }
        .checked()
    }

    /// Reads the content of an `org.usir.dm.recall` to-device message of the
    /// peer's `device` about the direct chat `room_id`. For the caller to
    /// check: that the registered identity of the peer vouches for `device`.
    pub fn from_content(room_id: &RoomId, content: &Value, device: &DeviceId) -> Result<Self> {
        let invalid = || UsirError::invalid_input("not an org.usir.dm.recall for this room");
        if !is_about(room_id, content) {
            return Err(invalid());
        }
        let number = |key: &str| content.get(key).and_then(Value::as_u64).ok_or_else(invalid);
        let id = content.get("message_id").and_then(Value::as_str).ok_or_else(invalid)?;
        Self {
            id: MessageId::new(id),
            epoch: number("epoch")?,
            seq: number("seq")?,
            clock: number("clock")?,
            message_seq: content.get("message_seq").map(|_| number("message_seq")).transpose()?,
            device: device.clone(),
        }
        .checked()
    }

    fn checked(self) -> Result<Self> {
        for seq in [Some(self.seq), self.message_seq].into_iter().flatten() {
            check_id_and_numbers(&self.id, self.epoch, seq, self.clock)?;
        }
        Ok(self)
    }
}

fn check_id_and_numbers(id: &MessageId, epoch: u64, seq: u64, clock: u64) -> Result<()> {
    if !is_uuid_v7(id.as_str()) {
        return Err(UsirError::invalid_input("message IDs are lowercase UUIDs version 7"));
    }
    if seq == 0 || seq > MAX_JSON_INT || epoch > MAX_JSON_INT || clock > MAX_JSON_INT {
        return Err(UsirError::invalid_input("seq, epoch or clock out of range"));
    }
    Ok(())
}

/// Whether `content` is that of a to-device message about the direct chat
/// `room_id`.
fn is_about(room_id: &RoomId, content: &Value) -> bool {
    let version = content.get("v").and_then(Value::as_u64);
    let room = content.get("room_id").and_then(Value::as_str);
    room == Some(room_id.as_str()) && version.is_some_and(|v| v >= FIELDS_VERSION)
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

/// Something that goes to the peer: a message, or the recall of one.
#[derive(Clone, Copy, Debug)]
pub(super) struct Numbered<'a> {
    /// The message.
    pub id: &'a MessageId,
    pub epoch: u64,
    pub seq: u64,
    /// The clock of the message.
    pub clock: u64,
}

impl Numbered<'_> {
    /// The content of the room event `org.usir.dm.msg` with `message`.
    pub fn room_content(self, message: &Message) -> Value {
        let mut fields = dm_fields(self.id, self.clock, message.reply_to.as_ref());
        fields["epoch"] = json!(self.epoch);
        fields["seq"] = json!(self.seq);
        with_fields(message.content.clone(), fields)
    }

    /// The `Msg` frame with `message`. The peer's phone gets its files from
    /// this one, and not from where the server may have them.
    pub fn msg_frame(self, message: &Message) -> Msg {
        let content = without_places(message.content.clone());
        Msg {
            message_id: self.id.to_string(),
            seq: self.seq,
            epoch: self.epoch,
            clock: self.clock,
            kind: kind_of(&content) as i32,
            body: serde_json::to_vec(&content).expect("JSON serializes"),
            reply_to: message.reply_to.as_ref().map(ToString::to_string).unwrap_or_default(),
        }
    }

    /// The content of the to-device message `org.usir.dm.recall` about the
    /// direct chat `room_id`.
    pub fn recall_content(self, room_id: &RoomId, message_seq: Option<u64>) -> Value {
        let mut content = json!({
            "v": FIELDS_VERSION,
            "room_id": room_id,
            "message_id": self.id,
            "seq": self.seq,
            "epoch": self.epoch,
            "clock": self.clock,
        });
        if let Some(message_seq) = message_seq {
            content["message_seq"] = json!(message_seq);
        }
        content
    }

    /// The `Recall` frame.
    pub fn recall_frame(self, message_seq: Option<u64>) -> Recall {
        Recall {
            message_id: self.id.to_string(),
            seq: self.seq,
            epoch: self.epoch,
            clock: self.clock,
            message_seq: message_seq.unwrap_or_default(),
        }
    }
}

/// The value of [`DM_KEY`] in the archive. The number of a message is not in
/// it: it changes with every epoch, and matters only on the way.
pub(super) fn dm_fields(id: &MessageId, clock: u64, reply_to: Option<&MessageId>) -> Value {
    let mut fields = json!({ "v": FIELDS_VERSION, "id": id, "clock": clock });
    if let Some(reply_to) = reply_to {
        fields["reply_to"] = json!(reply_to);
    }
    fields
}

/// `content` with the delivery fields.
pub(super) fn with_fields(mut content: Map<String, Value>, fields: Value) -> Value {
    content.insert(DM_KEY.to_owned(), fields);
    Value::Object(content)
}

/// Takes the content of a message in the archive apart again: its clock, the
/// message that it answers, and what [`with_fields`] got.
pub(super) fn split_fields(content: &Value) -> Option<(u64, Option<MessageId>, Map<String, Value>)> {
    let mut content = content.as_object()?.clone();
    let fields = content.remove(DM_KEY)?;
    let reply_to = fields.get("reply_to").and_then(Value::as_str).map(MessageId::new);
    Some((fields.get("clock")?.as_u64()?, reply_to, content))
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
    if !is_about(room_id, content) {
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

    use usir_types::{ConversationId, RoomKeyId, Timestamp, UserId};

    const ID: &str = "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e";
    /// What a phone notes about a message, in its archive.
    const OF_THE_PHONE: &str = "org.usir.local";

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
                room_key: RoomKeyId::new("session"),
            },
            replaces: None,
            sent_as: None,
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

    /// A message of Alice with an image, of which `places` says where it is.
    fn image(places: Value) -> IncomingMsg {
        let mut content = json!({
            "msgtype": "m.image",
            "body": "sea.jpg",
            "info": { "size": 9, "org.usir.sha256": "hash" },
            "org.usir.dm": { "v": 1, "id": ID, "seq": 1, "epoch": 0, "clock": 5 },
        });
        for (key, value) in places.as_object().unwrap() {
            content[key] = value.clone();
        }
        IncomingMsg::from_room_event(&room_event(content)).unwrap()
    }

    fn as_archived(msg: &IncomingMsg) -> MessageRecord {
        MessageRecord {
            conversation: ConversationId::new("dm/!dm:example.org"),
            id: msg.id.clone(),
            sender: UserId::new("@alice:example.org"),
            timestamp: Timestamp::from_millis(5),
            event_id: None,
            content: msg.archived(),
        }
    }

    #[test]
    fn a_copy_tells_where_the_files_of_a_message_are() {
        let (first, second) = (json!({ "url": "mxc://a/1" }), json!({ "url": "mxc://a/2" }));
        let over_a_channel = as_archived(&image(json!({})));
        let copy = image(json!({ "file": first }));
        let kept = copy.with_its_places(&over_a_channel).unwrap();
        assert_eq!(kept, as_archived(&copy));
        assert_eq!(copy.with_its_places(&kept), None, "nothing new");
        let later = image(json!({ "file": second }));
        assert_eq!(later.with_its_places(&kept), Some(as_archived(&later)));
        let another = image(json!({ "file": second, "body": "beach.jpg" }));
        assert_eq!(another.with_its_places(&kept), None);
    }

    #[test]
    fn only_encrypted_files_of_an_event_count() {
        let secret = json!({ "url": "mxc://a/1" });
        let mut info = json!({
            "size": 9,
            "org.usir.sha256": "hash",
            "thumbnail_url": "mxc://a/2",
            "thumbnail_file": secret,
        });
        let msg = image(json!({ "url": "mxc://a/3", "file": secret, "info": info }));
        info.as_object_mut().unwrap().remove("thumbnail_url");
        assert_eq!(msg.content["info"], info);
        assert_eq!(msg.content["file"], secret);
        assert!(!msg.content.contains_key("url"));

        // Over a channel the files come from the phone, and from nowhere else.
        let frame = Msg {
            message_id: ID.to_owned(),
            seq: 1,
            epoch: 0,
            clock: 5,
            body: serde_json::to_vec(&msg.content).unwrap(),
            ..Msg::default()
        };
        let msg = IncomingMsg::from_frame(&frame, &DeviceId::new("ALICEPHONE")).unwrap();
        assert_eq!(msg.content["info"], json!({ "size": 9, "org.usir.sha256": "hash" }));
        assert!(!msg.content.contains_key("file"));
    }

    #[test]
    fn a_copy_leaves_the_marks_to_the_phone() {
        let place = json!({ "url": "mxc://a/1" });
        let mut kept = as_archived(&image(json!({})));
        kept.content[OF_THE_PHONE] = json!({ "heard": true });
        let made_up = json!({ "file": place, "org.usir.recalled": {}, "org.usir.unproven": true });
        let mut now = kept.clone();
        now.content["file"] = place;
        assert_eq!(image(made_up).with_its_places(&kept), Some(now));
    }

    #[test]
    fn a_recall_says_the_same_on_a_channel_and_through_the_server() {
        let (room, device) = (RoomId::new("!dm:example.org"), DeviceId::new("ALICEPHONE"));
        let id = MessageId::new(ID);
        let numbered = Numbered {
            id: &id,
            epoch: 1_797_465_600_000,
            seq: 44,
            clock: 1_797_465_723_456,
        };
        for message_seq in [None, Some(42)] {
            let recall = IncomingRecall {
                id: id.clone(),
                epoch: 1_797_465_600_000,
                seq: 44,
                clock: 1_797_465_723_456,
                message_seq,
                device: device.clone(),
            };
            let content = numbered.recall_content(&room, message_seq);
            assert_eq!(content.get("message_seq").is_some(), message_seq.is_some());
            assert_eq!(IncomingRecall::from_content(&room, &content, &device).unwrap(), recall);
            let frame = numbered.recall_frame(message_seq);
            assert_eq!(IncomingRecall::from_frame(&frame, &device).unwrap(), recall);
        }
    }

    #[test]
    fn malformed_recalls_are_refused() {
        let (room, device) = (RoomId::new("!dm:example.org"), DeviceId::new("ALICEPHONE"));
        let content = json!({
            "v": 1, "room_id": room, "message_id": ID, "seq": 44, "epoch": 3, "clock": 5, "message_seq": 42,
        });
        let read = |content: &Value| IncomingRecall::from_content(&room, content, &device);
        assert!(read(&content).is_ok());
        let too_much = MAX_JSON_INT + 1;
        for (key, value) in [
            ("v", json!(0)),
            ("room_id", json!("!other:example.org")),
            ("message_id", json!("nope")),
            ("message_id", json!(ID.to_uppercase())),
            ("seq", json!(0)),
            ("seq", json!(too_much)),
            ("epoch", json!(too_much)),
            ("clock", json!(too_much)),
            ("clock", json!("5")),
            ("message_seq", json!(0)),
            ("message_seq", json!(too_much)),
            ("message_seq", Value::Null),
        ] {
            let mut broken = content.clone();
            broken[key] = value.clone();
            assert!(read(&broken).is_err(), "{key} {value}");
        }
        for key in ["v", "room_id", "message_id", "seq", "epoch", "clock"] {
            let mut broken = content.clone();
            broken.as_object_mut().unwrap().remove(key);
            assert!(read(&broken).is_err(), "no {key}");
        }

        let frame = Recall {
            message_id: ID.to_owned(),
            seq: 44,
            epoch: 3,
            clock: 5,
            message_seq: 42,
        };
        assert!(IncomingRecall::from_frame(&frame, &device).is_ok());
        for broken in [
            Recall {
                message_id: String::new(),
                ..frame.clone()
            },
            Recall {
                seq: 0,
                ..frame.clone()
            },
            Recall {
                epoch: too_much,
                ..frame.clone()
            },
            Recall {
                clock: too_much,
                ..frame.clone()
            },
            Recall {
                message_seq: too_much,
                ..frame.clone()
            },
        ] {
            assert!(IncomingRecall::from_frame(&broken, &device).is_err(), "{broken:?}");
        }
    }
}
