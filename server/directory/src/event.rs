// SPDX-License-Identifier: AGPL-3.0-only

//! Checks that a create event really is the community's space and was sent
//! from the server that lists it.
//!
//! From room version 12 on, a room ID is the reference hash of the room's
//! `m.room.create` event: `!` followed by the unpadded base64url of the
//! SHA-256 of the redacted event without `signatures` and `unsigned`, in
//! canonical JSON. So the create event that hashes to the space ID cannot be
//! forged, and its `sender` tells which server created the space. A server
//! that only has members in a community therefore cannot list it under its own
//! name: the space ID it submits does not belong to a create event sent from
//! that server.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::canonical::{self, CanonicalError};
use crate::ids;

/// Room versions whose room IDs are the hash of the create event, and whose
/// redaction rules this module implements.
pub const HASHED_ROOM_ID_VERSIONS: &[&str] = &["12"];

/// Top-level keys kept by the redaction algorithm of room versions 11 and 12.
const REDACTION_KEPT_KEYS: &[&str] = &[
    "event_id",
    "type",
    "room_id",
    "sender",
    "state_key",
    "content",
    "hashes",
    "signatures",
    "depth",
    "prev_events",
    "auth_events",
    "origin_server_ts",
];

/// Why a create event was not accepted. The variant names are reported to
/// the submitting server as the `reason` of `USIR_DIRECTORY_REJECTED`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CreateEventError {
    #[error("the create event is not an m.room.create state event")]
    NotCreateEvent,
    #[error("the create event carries a room_id, which room version 12 forbids")]
    HasRoomId,
    #[error("unsupported room version")]
    RoomVersion,
    #[error("the room is not a space")]
    NotSpace,
    #[error("the sender of the create event is not a user of the listing server")]
    ForeignCreator,
    #[error("the create event does not hash to the space ID")]
    HashMismatch,
    #[error("the create event is not canonical JSON: {0}")]
    NotCanonical(CanonicalError),
}

impl CreateEventError {
    /// Stable machine-readable reason.
    pub fn reason(&self) -> &'static str {
        match self {
            CreateEventError::NotCreateEvent => "not_create_event",
            CreateEventError::HasRoomId => "create_event_has_room_id",
            CreateEventError::RoomVersion => "unsupported_room_version",
            CreateEventError::NotSpace => "not_a_space",
            CreateEventError::ForeignCreator => "creator_not_on_server",
            CreateEventError::HashMismatch => "create_event_hash_mismatch",
            CreateEventError::NotCanonical(_) => "create_event_not_canonical",
        }
    }
}

/// Computes the room ID that a create event of a hashed-ID room version
/// stands for.
pub fn room_id_of_create_event(event: &Map<String, Value>) -> Result<String, CanonicalError> {
    let mut redacted = Map::new();
    for key in REDACTION_KEPT_KEYS {
        if let Some(value) = event.get(*key) {
            redacted.insert((*key).to_owned(), value.clone());
        }
    }
    // The content of m.room.create survives redaction whole (room versions
    // 11 and 12); signatures do not take part in the reference hash.
    redacted.remove("signatures");
    redacted.remove("unsigned");
    let bytes = canonical::to_canonical(&Value::Object(redacted))?;
    let hash = Sha256::digest(&bytes);
    Ok(format!("!{}", URL_SAFE_NO_PAD.encode(hash)))
}

/// Checks the create event served for `space_id` by `server_name`.
pub fn verify_create_event(
    server_name: &str,
    space_id: &str,
    create_event: &Value,
) -> Result<(), CreateEventError> {
    let event = create_event
        .as_object()
        .ok_or(CreateEventError::NotCreateEvent)?;
    if event.get("type").and_then(Value::as_str) != Some("m.room.create")
        || event.get("state_key").and_then(Value::as_str) != Some("")
    {
        return Err(CreateEventError::NotCreateEvent);
    }
    let content = event
        .get("content")
        .and_then(Value::as_object)
        .ok_or(CreateEventError::NotCreateEvent)?;
    if event.contains_key("room_id") {
        return Err(CreateEventError::HasRoomId);
    }
    match content.get("room_version").and_then(Value::as_str) {
        Some(v) if HASHED_ROOM_ID_VERSIONS.contains(&v) => {}
        _ => return Err(CreateEventError::RoomVersion),
    }
    if content.get("type").and_then(Value::as_str) != Some("m.space") {
        return Err(CreateEventError::NotSpace);
    }
    // Every creator must be a user of the listing server: the sender and,
    // in room version 12, the additional creators.
    let sender = event.get("sender").and_then(Value::as_str);
    if sender.and_then(ids::user_server_name) != Some(server_name) {
        return Err(CreateEventError::ForeignCreator);
    }
    if let Some(extra) = content.get("additional_creators") {
        let extra = extra.as_array().ok_or(CreateEventError::ForeignCreator)?;
        for creator in extra {
            if creator.as_str().and_then(ids::user_server_name) != Some(server_name) {
                return Err(CreateEventError::ForeignCreator);
            }
        }
    }
    let computed = room_id_of_create_event(event).map_err(CreateEventError::NotCanonical)?;
    if computed != space_id {
        return Err(CreateEventError::HashMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Computed with Synapse 1.167.0 (`make_event_from_dict(..., RoomVersions.V12).room_id`).
    const SPACE_ID: &str = "!rc6MlFfypvz1vWbKpOUN3v5-zmP2vH7ZoX0uiA-1gCk";

    fn create_event() -> Value {
        json!({
            "auth_events": [], "prev_events": [], "type": "m.room.create", "state_key": "",
            "sender": "@svc:hs1.usir.test", "content": {"room_version": "12", "type": "m.space"},
            "depth": 1, "origin_server_ts": 1765900000000_i64,
            "hashes": {"sha256": "x"}, "signatures": {"hs1.usir.test": {"ed25519:a": "y"}},
            "unsigned": {"age_ts": 1}, "origin": "hs1.usir.test",
        })
    }

    #[test]
    fn matches_synapse() {
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &create_event()),
            Ok(())
        );
    }

    #[test]
    fn signatures_unsigned_and_unknown_keys_do_not_count() {
        let mut ev = create_event();
        ev["signatures"] = json!({"other": {"ed25519:b": "z"}});
        ev["unsigned"] = json!({"age": 5});
        ev["junk"] = json!(true);
        assert_eq!(verify_create_event("hs1.usir.test", SPACE_ID, &ev), Ok(()));
    }

    #[test]
    fn another_server_cannot_list_it() {
        assert_eq!(
            verify_create_event("evil.example", SPACE_ID, &create_event()),
            Err(CreateEventError::ForeignCreator)
        );
    }

    #[test]
    fn a_forged_sender_changes_the_hash() {
        let mut ev = create_event();
        ev["sender"] = json!("@svc:evil.example");
        assert_eq!(
            verify_create_event("evil.example", SPACE_ID, &ev),
            Err(CreateEventError::HashMismatch)
        );
    }

    #[test]
    fn content_is_covered_by_the_hash() {
        let mut ev = create_event();
        ev["content"]["m.federate"] = json!(true);
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::HashMismatch)
        );
    }

    #[test]
    fn rejects_other_shapes() {
        let mut ev = create_event();
        ev["room_id"] = json!(SPACE_ID);
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::HasRoomId)
        );
        let mut ev = create_event();
        ev["content"]["room_version"] = json!("11");
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::RoomVersion)
        );
        let mut ev = create_event();
        ev["content"]
            .as_object_mut()
            .expect("object")
            .remove("type");
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::NotSpace)
        );
        let mut ev = create_event();
        ev["type"] = json!("m.room.member");
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::NotCreateEvent)
        );
        let mut ev = create_event();
        ev["content"]["additional_creators"] = json!(["@x:evil.example"]);
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::ForeignCreator)
        );
        assert_eq!(
            verify_create_event("hs1.usir.test", SPACE_ID, &json!([1])),
            Err(CreateEventError::NotCreateEvent)
        );
    }

    #[test]
    fn floats_in_the_event_are_rejected() {
        let mut ev = create_event();
        ev["depth"] = json!(1.5);
        assert!(matches!(
            verify_create_event("hs1.usir.test", SPACE_ID, &ev),
            Err(CreateEventError::NotCanonical(_))
        ));
    }
}
