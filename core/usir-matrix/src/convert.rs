// SPDX-License-Identifier: AGPL-3.0-only

//! Turns what the SDK made of a sync into [`SyncItem`]s.
//!
//! Events are passed on as JSON. Only the timeline of each room is passed
//! on: the state section of a sync describes state before the timeline and
//! is kept in the SDK's store, where [`MatrixGateway::state`] reads it.
//! To-device messages of Matrix's own types (`m.*`: room keys, key requests,
//! verification, secrets) are the SDK's business and never passed on.
//! Unencrypted ones are passed on only for the types in
//! [`PLAIN_TO_DEVICE_TYPES`], and those types only unencrypted.
//!
//! [`MatrixGateway::state`]: usir_types::MatrixGateway::state
//! [`PLAIN_TO_DEVICE_TYPES`]: usir_types::matrix::PLAIN_TO_DEVICE_TYPES

use matrix_sdk::deserialized_responses::{ProcessedToDeviceEvent, TimelineEvent, TimelineEventKind};
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::sync::SyncResponse;
use serde_json::Value;
use usir_types::matrix::{EventEncryption, RoomEvent, SyncItem, ToDeviceEvent, is_plain_to_device_type};
use usir_types::{DeviceId, EventId, RoomId, Timestamp, UserId};

/// The items of one sync, in this order: invites, then per room the
/// timeline and the room account data, then to-device messages.
pub(crate) fn sync_items(own_user: &str, response: &SyncResponse) -> Vec<SyncItem> {
    let mut items = Vec::new();

    for (room_id, invited) in &response.rooms.invited {
        let inviter = invited.invite_state.events.iter().find_map(|raw| {
            let event: Value = raw.deserialize_as_unchecked().ok()?;
            let is_own_invite = event["type"] == "m.room.member"
                && event["state_key"] == own_user
                && event["content"]["membership"] == "invite";
            is_own_invite
                .then(|| event["sender"].as_str().map(UserId::new))
                .flatten()
        });
        items.push(SyncItem::Invited {
            room_id: RoomId::new(room_id.as_str()),
            inviter,
        });
    }

    for (room_id, joined) in &response.rooms.joined {
        timeline_items(room_id, &joined.timeline.events, &mut items);
        for raw in &joined.account_data {
            let Ok(event) = raw.deserialize_as_unchecked::<Value>() else {
                continue;
            };
            let Some(event_type) = event["type"].as_str() else {
                continue;
            };
            items.push(SyncItem::RoomAccountData {
                room_id: RoomId::new(room_id.as_str()),
                event_type: event_type.to_owned(),
                content: event["content"].clone(),
            });
        }
    }

    for (room_id, left) in &response.rooms.left {
        timeline_items(room_id, &left.timeline.events, &mut items);
    }

    for event in &response.to_device {
        if let Some(event) = to_device_event(event) {
            items.push(SyncItem::ToDevice(event));
        }
    }
    items
}

fn timeline_items(room_id: &OwnedRoomId, events: &[TimelineEvent], items: &mut Vec<SyncItem>) {
    items.extend(
        events
            .iter()
            .filter_map(|event| room_event(room_id, event))
            .map(SyncItem::Timeline),
    );
}

/// One timeline event; `None` if it cannot be read, for example when it has
/// no event ID.
pub(crate) fn room_event(room_id: &OwnedRoomId, event: &TimelineEvent) -> Option<RoomEvent> {
    let (json, encryption) = match &event.kind {
        TimelineEventKind::Decrypted(decrypted) => (
            decrypted.event.deserialize_as_unchecked::<Value>().ok()?,
            EventEncryption::Decrypted {
                sender_device: decrypted
                    .encryption_info
                    .sender_device
                    .as_ref()
                    .map(|d| DeviceId::new(d.as_str())),
            },
        ),
        TimelineEventKind::UnableToDecrypt { event, .. } => (
            event.deserialize_as_unchecked::<Value>().ok()?,
            EventEncryption::UnableToDecrypt,
        ),
        TimelineEventKind::PlainText { event } => {
            (event.deserialize_as_unchecked::<Value>().ok()?, EventEncryption::Plain)
        }
    };
    event_fields(RoomId::new(room_id.as_str()), &json, encryption)
}

/// One event of the server's list of a room's current state; `None` if it
/// cannot be read or is not a state event.
pub(crate) fn state_event(room: &RoomId, json: &Value) -> Option<RoomEvent> {
    json["state_key"].as_str()?;
    event_fields(room.clone(), json, EventEncryption::Plain)
}

fn event_fields(room_id: RoomId, json: &Value, encryption: EventEncryption) -> Option<RoomEvent> {
    Some(RoomEvent {
        room_id,
        event_id: EventId::new(json["event_id"].as_str()?),
        sender: UserId::new(json["sender"].as_str()?),
        event_type: json["type"].as_str()?.to_owned(),
        state_key: json["state_key"].as_str().map(ToOwned::to_owned),
        origin_server_ts: Timestamp::from_millis(json["origin_server_ts"].as_i64().unwrap_or_default()),
        content: json
            .get("content")
            .cloned()
            .unwrap_or(Value::Object(Default::default())),
        encryption,
    })
}

fn to_device_event(event: &ProcessedToDeviceEvent) -> Option<ToDeviceEvent> {
    match event {
        ProcessedToDeviceEvent::Decrypted { raw, encryption_info } => {
            let json: Value = raw.deserialize_as_unchecked().ok()?;
            let event_type = json["type"].as_str()?;
            if event_type.starts_with("m.") || is_plain_to_device_type(event_type) {
                return None;
            }
            Some(ToDeviceEvent {
                sender: UserId::new(encryption_info.sender.as_str()),
                sender_device: encryption_info
                    .sender_device
                    .as_ref()
                    .map(|d| DeviceId::new(d.as_str())),
                event_type: event_type.to_owned(),
                content: content(&json),
            })
        }
        // The sender is the one the homeserver gives.
        ProcessedToDeviceEvent::PlainText(raw) => {
            let json: Value = raw.deserialize_as_unchecked().ok()?;
            let event_type = json["type"].as_str()?;
            if !is_plain_to_device_type(event_type) {
                return None;
            }
            Some(ToDeviceEvent {
                sender: UserId::new(json["sender"].as_str()?),
                sender_device: None,
                event_type: event_type.to_owned(),
                content: content(&json),
            })
        }
        ProcessedToDeviceEvent::UnableToDecrypt { .. } | ProcessedToDeviceEvent::Invalid(_) => None,
    }
}

fn content(json: &Value) -> Value {
    json.get("content")
        .cloned()
        .unwrap_or(Value::Object(Default::default()))
}

#[cfg(test)]
mod tests {
    use matrix_sdk::deserialized_responses::{
        AlgorithmInfo, EncryptionInfo, UnableToDecryptInfo, UnableToDecryptReason, VerificationLevel, VerificationState,
    };
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{owned_device_id, owned_room_id, owned_user_id};
    use serde_json::json;

    use super::*;

    fn raw<T>(json: Value) -> Raw<T> {
        Raw::new(&json).expect("serializable").cast_unchecked()
    }

    fn olm_info() -> EncryptionInfo {
        EncryptionInfo {
            sender: owned_user_id!("@alice:hs1.usir.test"),
            sender_device: Some(owned_device_id!("ALICEDEVICE")),
            forwarder: None,
            algorithm_info: AlgorithmInfo::OlmV1Curve25519AesSha2 {
                curve25519_public_key_base64: "curve".to_owned(),
            },
            verification_state: VerificationState::Unverified(VerificationLevel::UnsignedDevice),
        }
    }

    #[test]
    fn plain_state_events_keep_their_state_key() {
        let room = owned_room_id!("!room:hs1.usir.test");
        let event = TimelineEvent::from_plaintext(raw(json!({
            "type": "org.usir.test.state",
            "state_key": "k",
            "event_id": "$event",
            "sender": "@alice:hs1.usir.test",
            "origin_server_ts": 1_767_225_600_000_i64,
            "content": { "v": 1 },
        })));
        let got = room_event(&room, &event).expect("readable");
        assert_eq!(got.room_id, RoomId::new("!room:hs1.usir.test"));
        assert_eq!(got.event_id, EventId::new("$event"));
        assert_eq!(got.state_key.as_deref(), Some("k"));
        assert_eq!(got.origin_server_ts, Timestamp::from_millis(1_767_225_600_000));
        assert_eq!(got.content, json!({ "v": 1 }));
        assert_eq!(got.encryption, EventEncryption::Plain);
    }

    #[test]
    fn undecryptable_events_stay_encrypted() {
        let room = owned_room_id!("!room:hs1.usir.test");
        let event = TimelineEvent::from_utd(
            raw(json!({
                "type": "m.room.encrypted",
                "event_id": "$event",
                "sender": "@alice:hs1.usir.test",
                "origin_server_ts": 1,
                "content": { "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "x" },
            })),
            UnableToDecryptInfo {
                session_id: None,
                reason: UnableToDecryptReason::MissingMegolmSession { withheld_code: None },
            },
        );
        let got = room_event(&room, &event).expect("readable");
        assert_eq!(got.event_type, "m.room.encrypted");
        assert_eq!(got.state_key, None);
        assert_eq!(got.encryption, EventEncryption::UnableToDecrypt);
    }

    #[test]
    fn events_without_an_id_are_skipped() {
        let room = owned_room_id!("!room:hs1.usir.test");
        let event = TimelineEvent::from_plaintext(raw(json!({
            "type": "m.room.message",
            "sender": "@alice:hs1.usir.test",
            "content": {},
        })));
        assert_eq!(room_event(&room, &event), None);
    }

    #[test]
    fn only_decrypted_messages_of_our_own_types_reach_callers() {
        let custom = ProcessedToDeviceEvent::Decrypted {
            raw: raw(json!({
                "type": "org.usir.test.ping",
                "sender": "@alice:hs1.usir.test",
                "content": { "n": 1 },
            })),
            encryption_info: olm_info(),
        };
        assert_eq!(
            to_device_event(&custom),
            Some(ToDeviceEvent {
                sender: UserId::new("@alice:hs1.usir.test"),
                sender_device: Some(DeviceId::new("ALICEDEVICE")),
                event_type: "org.usir.test.ping".to_owned(),
                content: json!({ "n": 1 }),
            })
        );

        let room_key = ProcessedToDeviceEvent::Decrypted {
            raw: raw(json!({
                "type": "m.room_key",
                "sender": "@alice:hs1.usir.test",
                "content": { "session_key": "secret" },
            })),
            encryption_info: olm_info(),
        };
        assert_eq!(to_device_event(&room_key), None);

        let plain = ProcessedToDeviceEvent::PlainText(raw(json!({
            "type": "org.usir.test.ping",
            "sender": "@mallory:hs1.usir.test",
            "content": { "n": 2 },
        })));
        assert_eq!(to_device_event(&plain), None);
    }

    #[test]
    fn listed_types_come_only_unencrypted() {
        let closed = usir_types::matrix::PLAIN_TO_DEVICE_TYPES[0];
        let plain = ProcessedToDeviceEvent::PlainText(raw(json!({
            "type": closed,
            "sender": "@usir-service:hs1.usir.test",
            "content": { "v": 1, "outcome": "refused" },
        })));
        let got = to_device_event(&plain).expect("passed on");
        assert_eq!(
            got,
            ToDeviceEvent {
                sender: UserId::new("@usir-service:hs1.usir.test"),
                sender_device: None,
                event_type: closed.to_owned(),
                content: json!({ "v": 1, "outcome": "refused" }),
            }
        );
        assert!(!got.encrypted());

        let encrypted = ProcessedToDeviceEvent::Decrypted {
            raw: raw(json!({
                "type": closed,
                "sender": "@alice:hs1.usir.test",
                "content": { "v": 1, "outcome": "refused" },
            })),
            encryption_info: olm_info(),
        };
        assert_eq!(to_device_event(&encrypted), None, "listed types only unencrypted");

        let without_sender = ProcessedToDeviceEvent::PlainText(raw(json!({
            "type": closed,
            "content": {},
        })));
        assert_eq!(to_device_event(&without_sender), None);
    }
}
