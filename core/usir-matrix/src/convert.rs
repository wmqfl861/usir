// SPDX-License-Identifier: AGPL-3.0-only

//! Turns what the SDK made of a sync into [`SyncItem`]s.
//!
//! Events are passed on as JSON. A sync gives the latest few events of each
//! room as its timeline; the state changes older than those are in the state
//! section, and are passed on as [`SyncItem::State`] ahead of the timeline.
//! That section also says which changes of the timeline are in effect
//! ([`what_is_in_effect`]).
//! To-device messages of Matrix's own types (`m.*`: room keys, key requests,
//! verification, secrets) are the SDK's business and never passed on.
//! Unencrypted ones are passed on only for the types in
//! [`PLAIN_TO_DEVICE_TYPES`], and those types only unencrypted.
//!
//! [`PLAIN_TO_DEVICE_TYPES`]: usir_types::matrix::PLAIN_TO_DEVICE_TYPES

use std::collections::{BTreeSet, HashMap, HashSet};

use matrix_sdk::deserialized_responses::{
    AlgorithmInfo, EncryptionInfo, ProcessedToDeviceEvent, TimelineEvent, TimelineEventKind,
};
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use matrix_sdk::sync::{State, SyncResponse, Timeline};
use matrix_sdk_base::crypto::olm::KnownSenderData;
use matrix_sdk_base::crypto::types::DeviceKeys;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use usir_types::matrix::{EventEncryption, ReplacedState, RoomEvent, SyncItem, ToDeviceEvent, is_plain_to_device_type};
use usir_types::{
    DeviceId, DeviceKey, EventId, MasterKey, MessageId, Result, RoomId, RoomKeyId, Timestamp, UserId, UsirError,
};

use crate::history::Gap;

/// What this device knows of who encrypted something. A device that no
/// identity signed is in neither map.
#[derive(Default)]
pub(crate) struct Senders {
    /// The senders of Megolm sessions, by room and session ID. A session
    /// that came from elsewhere has none.
    pub(crate) sessions: HashMap<(OwnedRoomId, String), SessionSender>,
    /// The master keys that vouch now for the devices behind the sessions
    /// and the to-device messages, by account and device key.
    pub(crate) devices: HashMap<(OwnedUserId, DeviceKey), MasterKey>,
}

/// The device that a Megolm session is from.
pub(crate) struct SessionSender {
    pub(crate) key: DeviceKey,
    /// The device and the identity that had signed it when the SDK learned
    /// about both.
    pub(crate) noted: KnownSenderData,
}

impl SessionSender {
    pub(crate) fn device(&self) -> SendingDevice {
        SendingDevice {
            user: self.noted.user_id.clone(),
            key: self.key.clone(),
            device: None,
        }
    }
}

/// The items of one sync, in this order: per room the gap in its timeline,
/// the state changes that the timeline leaves out, the timeline, what is the
/// state instead of the timeline's last event, and the room account data; then the invites, the knocks and the to-device messages. In
/// one sync, a room can be both among those left and among the invites or
/// knocks: the account left it and was invited or knocked again.
///
/// `followed` are the rooms this device had as joined, with their state,
/// before the sync, which started from the token `since`. Of any other room
/// the state section is the whole state, and the member events of other
/// accounts stay out.
pub(crate) fn sync_items(
    own_user: &str,
    response: &SyncResponse,
    followed: &BTreeSet<OwnedRoomId>,
    since: Option<&str>,
    senders: &Senders,
) -> Vec<SyncItem> {
    let mut items = Vec::new();

    for (room_id, joined) in &response.rooms.joined {
        let all_members = followed.contains(room_id);
        let to = since.filter(|_| all_members);
        items.extend(gap_item(room_id, &joined.timeline, to, &response.next_batch));
        let timeline = what_is_in_effect(&joined.timeline.events, &joined.state);
        let (before, after) = state_items(own_user, room_id, &joined.state, &timeline, all_members);
        items.extend(before);
        items.extend(timeline_items(room_id, &timeline, senders));
        items.extend(after);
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
        let all_members = followed.contains(room_id);
        let to = since.filter(|_| all_members);
        items.extend(gap_item(room_id, &left.timeline, to, &response.next_batch));
        let timeline = what_is_in_effect(&left.timeline.events, &left.state);
        let (before, after) = state_items(own_user, room_id, &left.state, &timeline, all_members);
        items.extend(before);
        items.extend(timeline_items(room_id, &timeline, senders));
        items.extend(after);
    }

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

    items.extend(response.rooms.knocked.keys().map(|room_id| SyncItem::Knocked {
        room_id: RoomId::new(room_id.as_str()),
    }));

    items.extend(
        response
            .to_device
            .iter()
            .filter_map(|event| to_device_event(event, senders))
            .map(SyncItem::ToDevice),
    );
    items
}

/// What a sync that ended at the token `end` left out of a room before
/// `timeline`, up to the token `to`, or without one to the beginning of the
/// room.
///
/// Synapse calls the timeline of a room that is new to the account limited
/// also when it has everything.
fn gap_item(room_id: &OwnedRoomId, timeline: &Timeline, to: Option<&str>, end: &str) -> Option<SyncItem> {
    let gap = Gap::left_by(timeline, to, end)?;
    let first = timeline.events.first().map(TimelineEvent::raw);
    let first_type = first.and_then(|event| event.get_field::<String>("type").ok()?);
    if first_type.as_deref() == Some("m.room.create") {
        return None;
    }
    Some(SyncItem::Gap {
        room_id: RoomId::new(room_id.as_str()),
        gap: gap.to_text(),
    })
}

/// The events of `timeline` but for changes of the state that are not in effect
/// at its end, as far as `state` tells, and that none follows there which is
/// ([`SyncItem::Timeline`]). While nobody of a server is in a room, it hears of
/// nothing there. Once somebody joins it gets the state, and it may get what
/// was changed on the way to that only then, one change after the other.
///
/// Member events all stay: of those the section has only some.
fn what_is_in_effect<'a>(timeline: &'a [TimelineEvent], state: &State) -> Vec<&'a TimelineEvent> {
    let State::After(state) = state else {
        return timeline.iter().collect();
    };
    let in_effect: HashSet<Change> = state.iter().filter_map(Change::of).collect();
    // Of these the one in effect is there, or comes later.
    let mut settled = HashSet::new();
    let mut events: Vec<_> = timeline.iter().rev().collect();
    events.retain(|event| match Change::of(event.raw()) {
        Some(change) if change.event_type != MEMBER => {
            let is_in_effect = in_effect.contains(&change);
            let of = (change.event_type, change.state_key);
            settled.contains(&of) || (is_in_effect && settled.insert(of))
        }
        _ => true,
    });
    events.reverse();
    events
}

/// The type of the events that say who is in a room.
const MEMBER: &str = "m.room.member";

/// Which state event it is, and of what.
#[derive(PartialEq, Eq, Hash)]
struct Change {
    event_type: String,
    state_key: String,
    event_id: Option<String>,
}

impl Change {
    /// `None` when `event` is no state event.
    fn of<T>(event: &Raw<T>) -> Option<Self> {
        let field = |name| event.get_field::<String>(name).ok().flatten();
        Some(Self {
            event_type: field("type")?,
            state_key: field("state_key")?,
            event_id: field("event_id"),
        })
    }
}

/// The state section of a room, unless `all_members` without the member
/// events of other accounts: what `timeline` has no event of, to go before
/// it, and what is the state although it ends with another event of the same
/// type and state key, to go after it. That can be so with members
/// ([`what_is_in_effect`]).
fn state_items(
    own_user: &str,
    room_id: &OwnedRoomId,
    state: &State,
    timeline: &[&TimelineEvent],
    all_members: bool,
) -> (Vec<SyncItem>, Vec<SyncItem>) {
    // The last event of each type and state key.
    let in_timeline: HashMap<(String, String), Option<String>> = timeline
        .iter()
        .filter_map(|event| Change::of(event.raw()))
        .map(|change| ((change.event_type, change.state_key), change.event_id))
        .collect();
    let room = RoomId::new(room_id.as_str());
    let (events, at_the_end) = match state {
        State::Before(events) => (events, false),
        State::After(events) => (events, true),
    };
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for raw in events {
        let event = raw
            .deserialize_as_unchecked()
            .ok()
            .and_then(|raw| state_event(&room, &raw));
        let Some((event, state_key)) = event.and_then(|event| event.state_key.clone().map(|key| (event, key))) else {
            continue;
        };
        if !all_members && event.event_type == MEMBER && state_key != own_user {
            continue;
        }
        match in_timeline.get(&(event.event_type.clone(), state_key)) {
            None => before.push(SyncItem::State(event)),
            Some(last) if at_the_end && last.as_deref() != Some(event.event_id.as_str()) => {
                after.push(SyncItem::State(event));
            }
            Some(_) => {}
        }
    }
    (before, after)
}

fn timeline_items(
    room_id: &OwnedRoomId,
    events: &[&TimelineEvent],
    senders: &Senders,
) -> impl Iterator<Item = SyncItem> {
    let events = events.iter().filter(|event| !is_deleted(event));
    let events = events.filter_map(|event| room_event(room_id, event, senders));
    events.map(SyncItem::Timeline)
}

/// Whether `event` is a message that was deleted. The server gives what is
/// left of it, its type and an empty content, and the deletion with it.
pub(crate) fn is_deleted(event: &TimelineEvent) -> bool {
    #[derive(Deserialize)]
    struct Remains {
        state_key: Option<IgnoredAny>,
        #[serde(default)]
        unsigned: Unsigned,
    }
    #[derive(Default, Deserialize)]
    struct Unsigned {
        redacted_because: Option<IgnoredAny>,
    }
    let remains = event.raw().deserialize_as_unchecked::<Remains>();
    remains.is_ok_and(|event| event.state_key.is_none() && event.unsigned.redacted_because.is_some())
}

/// One timeline event; `None` if it cannot be read, for example when it has
/// no event ID.
pub(crate) fn room_event(room_id: &OwnedRoomId, event: &TimelineEvent, senders: &Senders) -> Option<RoomEvent> {
    let (json, encryption) = match &event.kind {
        TimelineEventKind::Decrypted(event) => (
            event.event.deserialize_as_unchecked::<Value>().ok()?,
            decrypted(room_id, &event.encryption_info, senders),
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

/// Who encrypted an event of `room_id`, and with which key.
pub(crate) fn decrypted(room_id: &OwnedRoomId, info: &EncryptionInfo, senders: &Senders) -> EventEncryption {
    EventEncryption::Decrypted {
        sender_device: info.sender_device.as_ref().map(|d| DeviceId::new(d.as_str())),
        sender_master_key: sender_master_key(room_id, info, senders),
        // Always there: only what older versions of the SDK stored lacks it.
        room_key: RoomKeyId::new(info.session_id().unwrap_or_default()),
    }
}

/// `event`, which could not be decrypted, as the server gave it: what the SDK
/// needs of that to decrypt it, and what it takes over from there.
pub(crate) fn sealed(event: &RoomEvent) -> Result<Raw<OriginalSyncRoomEncryptedEvent>> {
    let json = json!({
        "type": event.event_type,
        "event_id": event.event_id,
        "sender": event.sender,
        "origin_server_ts": event.origin_server_ts.as_millis(),
        "content": event.content,
        "unsigned": { "transaction_id": event.sent_as },
    });
    let raw = Raw::new(&json).map_err(|e| UsirError::invalid_input(format!("an encrypted event: {e}")))?;
    Ok(raw.cast_unchecked())
}

/// The master key behind the device that `info` names as the sender of an
/// event: the one that vouches for it now, otherwise the one noted with the
/// session. The session must be that device's and the account's: a server
/// can put one account's name on another one's message.
fn sender_master_key(room_id: &OwnedRoomId, info: &EncryptionInfo, senders: &Senders) -> Option<MasterKey> {
    let device = info.sender_device.as_ref()?;
    let SessionSender { key, noted } = senders
        .sessions
        .get(&(room_id.clone(), info.session_id()?.to_owned()))?;
    if noted.user_id != info.sender || noted.device_id.as_ref() != Some(device) {
        return None;
    }
    let now = senders.devices.get(&(info.sender.clone(), key.clone())).cloned();
    now.or_else(|| Some(MasterKey::new(noted.master_key.to_base64())))
}

/// One event of the server's list of a room's current state; `None` if it
/// cannot be read or is not a state event.
pub(crate) fn state_event(room: &RoomId, json: &Value) -> Option<RoomEvent> {
    json["state_key"].as_str()?;
    event_fields(room.clone(), json, EventEncryption::Plain)
}

fn event_fields(room_id: RoomId, json: &Value, encryption: EventEncryption) -> Option<RoomEvent> {
    // State events are never encrypted. A state key in a decrypted message is
    // one that its sender wrote there, for it to pass as the room's state.
    let state_key = json["state_key"]
        .as_str()
        .filter(|_| encryption == EventEncryption::Plain);
    Some(RoomEvent {
        room_id,
        event_id: EventId::new(json["event_id"].as_str()?),
        sender: UserId::new(json["sender"].as_str()?),
        event_type: json["type"].as_str()?.to_owned(),
        state_key: state_key.map(ToOwned::to_owned),
        origin_server_ts: Timestamp::said_by_server(json["origin_server_ts"].as_i64().unwrap_or_default()),
        content: json
            .get("content")
            .cloned()
            .unwrap_or(Value::Object(Default::default())),
        encryption,
        replaces: state_key.and_then(|_| replaced(json)),
        sent_as: json["unsigned"]["transaction_id"].as_str().map(MessageId::new),
    })
}

/// What a state event took the place of, as the account's server added it.
fn replaced(json: &Value) -> Option<ReplacedState> {
    let unsigned = &json["unsigned"];
    Some(ReplacedState {
        event_id: EventId::new(unsigned["replaces_state"].as_str()?),
        content: unsigned
            .get("prev_content")
            .filter(|content| content.is_object())
            .cloned(),
    })
}

/// The device that encrypted a message.
pub(crate) struct SendingDevice {
    pub(crate) user: OwnedUserId,
    /// The key it encrypted with. The SDK has checked that.
    pub(crate) key: DeviceKey,
    /// The device's keys as a to-device message brings them along
    /// (MSC4147), with the signatures they had when the device sent it.
    pub(crate) device: Option<DeviceKeys>,
}

/// Who encrypted a to-device message that is passed on.
pub(crate) fn olm_sender(event: &ProcessedToDeviceEvent) -> Option<SendingDevice> {
    let (json, info, key) = olm_message(event)?;
    let device = ["sender_device_keys", "org.matrix.msc4147.device_keys"]
        .into_iter()
        .find_map(|field| serde_json::from_value(json.get(field)?.clone()).ok());
    Some(SendingDevice {
        user: info.sender.clone(),
        key,
        device,
    })
}

/// A decrypted to-device message that is passed on, and the key it was
/// encrypted with.
fn olm_message(event: &ProcessedToDeviceEvent) -> Option<(Value, &EncryptionInfo, DeviceKey)> {
    let ProcessedToDeviceEvent::Decrypted { raw, encryption_info } = event else {
        return None;
    };
    let AlgorithmInfo::OlmV1Curve25519AesSha2 {
        curve25519_public_key_base64: key,
    } = &encryption_info.algorithm_info
    else {
        return None;
    };
    let json: Value = raw.deserialize_as_unchecked().ok()?;
    let event_type = json["type"].as_str()?;
    let passed_on = !event_type.starts_with("m.") && !is_plain_to_device_type(event_type);
    passed_on.then(|| (json, encryption_info, DeviceKey::new(key)))
}

/// Whether the app gets `event`.
pub(crate) fn is_passed_on(event: &ProcessedToDeviceEvent) -> bool {
    to_device_event(event, &Senders::default()).is_some()
}

fn to_device_event(event: &ProcessedToDeviceEvent, senders: &Senders) -> Option<ToDeviceEvent> {
    if let Some((json, info, key)) = olm_message(event) {
        let sender_master_key = senders.devices.get(&(info.sender.clone(), key.clone())).cloned();
        return Some(ToDeviceEvent {
            sender: UserId::new(info.sender.as_str()),
            sender_device: info.sender_device.as_ref().map(|d| DeviceId::new(d.as_str())),
            sender_key: Some(key),
            sender_master_key,
            event_type: json["type"].as_str()?.to_owned(),
            content: content(&json),
        });
    }
    // The sender of a message in the clear is the one the homeserver gives.
    let ProcessedToDeviceEvent::PlainText(raw) = event else {
        return None;
    };
    let json: Value = raw.deserialize_as_unchecked().ok()?;
    let event_type = json["type"].as_str()?;
    if !is_plain_to_device_type(event_type) {
        return None;
    }
    Some(ToDeviceEvent {
        sender: UserId::new(json["sender"].as_str()?),
        sender_device: None,
        sender_key: None,
        sender_master_key: None,
        event_type: event_type.to_owned(),
        content: content(&json),
    })
}

fn content(json: &Value) -> Value {
    json.get("content")
        .cloned()
        .unwrap_or(Value::Object(Default::default()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk::deserialized_responses::{
        AlgorithmInfo, DecryptedRoomEvent, EncryptionInfo, UnableToDecryptInfo, UnableToDecryptReason,
        VerificationLevel, VerificationState,
    };
    use matrix_sdk::ruma::api::client::sync::sync_events::v3::{InvitedRoom, KnockedRoom};
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{owned_device_id, owned_room_id, owned_user_id};
    use matrix_sdk::sync::{JoinedRoomUpdate, LeftRoomUpdate};
    use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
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

    fn ping() -> ProcessedToDeviceEvent {
        ProcessedToDeviceEvent::Decrypted {
            raw: raw(json!({
                "type": "org.usir.test.ping",
                "sender": "@alice:hs1.usir.test",
                "content": { "n": 1 },
            })),
            encryption_info: olm_info(),
        }
    }

    fn sent(id: &str, event_type: &str, state_key: Option<&str>) -> Value {
        let mut event = json!({
            "type": event_type,
            "event_id": id,
            "sender": "@alice:hs1.usir.test",
            "origin_server_ts": 1,
            "content": {},
        });
        if let Some(state_key) = state_key {
            event["state_key"] = json!(state_key);
        }
        event
    }

    fn timeline(events: Vec<Value>) -> matrix_sdk::sync::Timeline {
        matrix_sdk::sync::Timeline {
            events: events
                .into_iter()
                .map(|event| TimelineEvent::from_plaintext(raw(event)))
                .collect(),
            ..Default::default()
        }
    }

    fn state(events: Vec<Value>) -> State {
        State::Before(events.into_iter().map(raw).collect())
    }

    /// What tells the items of a sync apart, in a word each.
    fn labels(items: &[SyncItem]) -> Vec<String> {
        let label = |item: &SyncItem| match item {
            SyncItem::Gap { gap, .. } => format!("gap {gap}"),
            SyncItem::State(event) => format!("state {}", event.event_id),
            SyncItem::Timeline(event) => format!("timeline {}", event.event_id),
            SyncItem::RoomAccountData { event_type, .. } => format!("account data {event_type}"),
            SyncItem::Invited { room_id, inviter } => format!("invited {room_id} {}", inviter.is_some()),
            SyncItem::Knocked { room_id } => format!("knocked {room_id}"),
            SyncItem::ToDevice(event) => event.event_type.clone(),
            other => format!("{other:?}"),
        };
        items.iter().map(label).collect()
    }

    const OWN: &str = "@bob:hs1.usir.test";

    #[test]
    fn a_sync_comes_in_order() {
        let (joined, left) = (owned_room_id!("!a:hs1.usir.test"), owned_room_id!("!b:hs1.usir.test"));
        let mut response = SyncResponse {
            to_device: vec![ping()],
            ..Default::default()
        };
        let rooms = &mut response.rooms;
        rooms.joined.insert(
            joined.clone(),
            JoinedRoomUpdate {
                timeline: timeline(vec![
                    sent("$2", "m.room.message", None),
                    sent("$3", "m.room.name", Some("")),
                ]),
                state: state(vec![sent("$1", "m.room.topic", Some(""))]),
                account_data: vec![raw(json!({ "type": "m.fully_read", "content": {} }))],
                ..Default::default()
            },
        );
        // Left, then invited and asked to be let in again, all since the
        // last sync.
        rooms.left.insert(
            left.clone(),
            LeftRoomUpdate {
                timeline: timeline(vec![sent("$4", "m.room.member", Some(OWN))]),
                ..Default::default()
            },
        );
        let mut invited = InvitedRoom::default();
        invited.invite_state.events = vec![raw(json!({
            "type": "m.room.member",
            "sender": "@alice:hs1.usir.test",
            "state_key": OWN,
            "content": { "membership": "invite" },
        }))];
        rooms.invited.insert(left.clone(), invited);
        rooms.knocked.insert(left.clone(), KnockedRoom::default());

        let followed = BTreeSet::from([joined]);
        let items = sync_items(OWN, &response, &followed, Some("s1"), &Senders::default());
        assert_eq!(
            labels(&items),
            [
                "state $1",
                "timeline $2",
                "timeline $3",
                "account data m.fully_read",
                "timeline $4",
                "invited !b:hs1.usir.test true",
                "knocked !b:hs1.usir.test",
                "org.usir.test.ping",
            ]
        );
    }

    /// Of a deleted message the server still gives that there was one.
    #[test]
    fn deleted_messages_do_not_come() {
        let deleted = |id: &str, event_type: &str, state_key: Option<&str>| {
            let mut event = sent(id, event_type, state_key);
            event["unsigned"] = json!({ "age": 5, "redacted_because": sent("$6", "m.room.redaction", None) });
            event
        };
        let mut events = timeline(vec![
            deleted("$1", "m.room.message", None),
            // A state event keeps its place in the state.
            deleted("$2", "m.room.topic", Some("")),
            sent("$3", "m.room.message", None),
            sent("$6", "m.room.redaction", None),
        ]);
        let info = UnableToDecryptInfo {
            session_id: None,
            reason: UnableToDecryptReason::MalformedEncryptedEvent,
        };
        let encrypted = raw(deleted("$4", "m.room.encrypted", None));
        events.events.push(TimelineEvent::from_utd(encrypted, info));
        let mut response = SyncResponse::default();
        response.rooms.joined.insert(
            owned_room_id!("!a:hs1.usir.test"),
            JoinedRoomUpdate {
                timeline: events,
                ..Default::default()
            },
        );
        let items = sync_items(OWN, &response, &BTreeSet::new(), None, &Senders::default());
        assert_eq!(labels(&items), ["timeline $2", "timeline $3", "timeline $6"]);
    }

    #[test]
    fn a_limited_timeline_leaves_a_gap_before_it() {
        let room = owned_room_id!("!a:hs1.usir.test");
        let of_sync = |timeline: Timeline, joined: bool, followed: bool| {
            let mut response = SyncResponse {
                next_batch: "s2".to_owned(),
                ..Default::default()
            };
            let state = state(vec![sent("$1", "m.room.topic", Some(""))]);
            if joined {
                let update = JoinedRoomUpdate {
                    timeline,
                    state,
                    ..Default::default()
                };
                response.rooms.joined.insert(room.clone(), update);
            } else {
                let update = LeftRoomUpdate {
                    timeline,
                    state,
                    ..Default::default()
                };
                response.rooms.left.insert(room.clone(), update);
            }
            let followed: BTreeSet<OwnedRoomId> = followed.then(|| room.clone()).into_iter().collect();
            labels(&sync_items(OWN, &response, &followed, Some("s1"), &Senders::default()))
        };
        let limited = |first: Value| Timeline {
            limited: true,
            prev_batch: Some("p1".to_owned()),
            ..timeline(vec![first, sent("$3", "m.room.message", None)])
        };
        let message = || sent("$2", "m.room.message", None);
        let rest = ["state $1", "timeline $2", "timeline $3"];

        for joined in [true, false] {
            let up_to_the_last_sync = of_sync(limited(message()), joined, true);
            assert_eq!(up_to_the_last_sync[0], r#"gap {"from":"p1","to":"s1"}"#);
            assert_eq!(up_to_the_last_sync[1..], rest);
            let up_to_the_beginning = of_sync(limited(message()), joined, false);
            assert_eq!(
                up_to_the_beginning[0],
                r#"gap {"from":"s2","known":["$2","$3"],"to":null}"#
            );
            assert_eq!(up_to_the_beginning[1..], rest);
        }
        let complete = Timeline {
            limited: false,
            ..limited(message())
        };
        let without_a_token = Timeline {
            prev_batch: None,
            ..limited(message())
        };
        let from_the_creation = limited(sent("$2", "m.room.create", Some("")));
        for timeline in [complete, without_a_token, from_the_creation] {
            assert_eq!(of_sync(timeline, true, false), rest);
        }

        let nothing_of_it = Timeline {
            events: Vec::new(),
            ..limited(message())
        };
        for joined in [true, false] {
            assert_eq!(
                of_sync(nothing_of_it.clone(), joined, true),
                [r#"gap {"from":"p1","to":"s1"}"#, "state $1"]
            );
        }
    }

    #[test]
    fn state_comes_only_where_the_timeline_has_nothing_later() {
        let room = owned_room_id!("!a:hs1.usir.test");
        let mut response = SyncResponse::default();
        let update = JoinedRoomUpdate {
            timeline: timeline(vec![
                sent("$6", "m.room.topic", Some("")),
                sent("$7", "m.room.message", None),
            ]),
            state: state(vec![
                sent("$1", "m.room.topic", Some("")),
                sent("$2", "m.room.name", Some("")),
                sent("$3", "m.room.member", Some(OWN)),
                sent("$4", "m.room.member", Some("@carol:hs1.usir.test")),
                sent("$5", "m.room.topic", Some("another key")),
            ]),
            ..Default::default()
        };
        response.rooms.joined.insert(room.clone(), update);

        let known = sync_items(OWN, &response, &BTreeSet::from([room]), None, &Senders::default());
        assert_eq!(
            labels(&known),
            [
                "state $2",
                "state $3",
                "state $4",
                "state $5",
                "timeline $6",
                "timeline $7"
            ]
        );
        let new = sync_items(OWN, &response, &BTreeSet::new(), None, &Senders::default());
        assert_eq!(
            labels(&new),
            ["state $2", "state $3", "state $5", "timeline $6", "timeline $7"],
            "of a new room, which brings its whole state, not the other members"
        );
    }

    /// What is left of a timeline, and of the state that comes with it, in a
    /// room that the account is in or has left.
    fn of_room(joined: bool, timeline_events: &[Value], state: State) -> Vec<String> {
        let room = owned_room_id!("!a:hs1.usir.test");
        let timeline = timeline(timeline_events.to_vec());
        let mut response = SyncResponse::default();
        if joined {
            let update = JoinedRoomUpdate {
                timeline,
                state,
                ..Default::default()
            };
            response.rooms.joined.insert(room.clone(), update);
        } else {
            let update = LeftRoomUpdate {
                timeline,
                state,
                ..Default::default()
            };
            response.rooms.left.insert(room.clone(), update);
        }
        labels(&sync_items(
            OWN,
            &response,
            &BTreeSet::from([room]),
            None,
            &Senders::default(),
        ))
    }

    /// Two people changed the topic at the same time: the servers kept the
    /// one of $2, and the other arrived later. Before that it was $1.
    #[test]
    fn the_state_at_the_end_of_the_timeline_is_the_last_word() {
        let carol = Some("@carol:hs1.usir.test");
        let timeline = [
            sent("$1", "m.room.topic", Some("")),
            sent("$2", "m.room.topic", Some("")),
            sent("$3", "m.room.topic", Some("")),
            sent("$4", "m.room.member", carol),
            sent("$5", "m.room.member", carol),
            sent("$6", "m.room.name", Some("")),
        ];
        let section = || {
            let events = [
                sent("$2", "m.room.topic", Some("")),
                sent("$4", "m.room.member", carol),
                sent("$6", "m.room.name", Some("")),
                sent("$7", "m.room.avatar", Some("")),
            ];
            events.into_iter().map(raw).collect()
        };
        for joined in [true, false] {
            let at_the_end = of_room(joined, &timeline, State::After(section()));
            let members = ["timeline $4", "timeline $5"];
            assert_eq!(at_the_end[..3], ["state $7", "timeline $1", "timeline $2"]);
            assert_eq!(at_the_end[3..5], members);
            assert_eq!(
                at_the_end[5..],
                ["timeline $6", "state $4"],
                "of members the last word comes at the end"
            );
            // What was the state before the timeline is out of date.
            let at_the_start = of_room(joined, &timeline, State::Before(section()));
            assert_eq!(at_the_start[0], "state $7");
            assert_eq!(at_the_start[1..], [1, 2, 3, 4, 5, 6].map(|n| format!("timeline ${n}")));
        }
    }

    /// The account came into the room, and its server got what was changed
    /// while none of its accounts was there only after that, one by one. What
    /// is in effect had come with the join, or comes now.
    #[test]
    fn what_was_changed_long_ago_is_no_change() {
        let timeline = [
            sent("$1", "m.room.topic", Some("")),
            sent("$2", "m.room.message", None),
            sent("$3", "m.room.topic", Some("of something else")),
            sent("$4", "m.room.topic", Some("")),
            sent("$5", "m.room.member", Some("@carol:hs1.usir.test")),
            sent("$6", "m.room.member", Some(OWN)),
        ];
        let others = ["timeline $2", "timeline $5", "timeline $6"];
        for joined in [true, false] {
            let all = of_room(joined, &timeline, State::Before(Vec::new()));
            assert_eq!(all, [1, 2, 3, 4, 5, 6].map(|n| format!("timeline ${n}")));
            let known = of_room(joined, &timeline, State::After(Vec::new()));
            assert_eq!(known, others);
            let now = State::After(vec![raw(sent("$7", "m.room.topic", Some("")))]);
            let new = of_room(joined, &timeline, now);
            assert_eq!(new[0], "state $7");
            assert_eq!(new[1..], others);
        }
    }

    /// The master key goes only with the account and the device that the
    /// session is known to be from. It is the one that vouches for the
    /// device now, and without one the one noted with the session.
    #[test]
    fn messages_name_the_master_key_behind_their_session() {
        let room = owned_room_id!("!a:hs1.usir.test");
        let master_key = Ed25519SecretKey::new().public_key();
        let sender = SessionSender {
            key: DeviceKey::new("curve"),
            noted: KnownSenderData {
                user_id: owned_user_id!("@alice:hs1.usir.test"),
                device_id: Some(owned_device_id!("ALICEDEVICE")),
                master_key: Box::new(master_key),
            },
        };
        let mut senders = Senders::default();
        senders.sessions.insert((room.clone(), "session".to_owned()), sender);

        let named = |senders: &Senders, sender: OwnedUserId, session: &str, in_room: &OwnedRoomId| {
            let info = EncryptionInfo {
                sender,
                algorithm_info: AlgorithmInfo::MegolmV1AesSha2 {
                    curve25519_key: "curve".to_owned(),
                    sender_claimed_keys: Default::default(),
                    session_id: Some(session.to_owned()),
                },
                ..olm_info()
            };
            let event = TimelineEvent::from_decrypted(
                DecryptedRoomEvent {
                    event: raw(sent("$1", "m.room.message", None)),
                    encryption_info: Arc::new(info),
                    unsigned_encryption_info: None,
                },
                None,
            );
            match room_event(in_room, &event, senders).expect("readable").encryption {
                EventEncryption::Decrypted {
                    sender_device,
                    sender_master_key,
                    room_key,
                } => {
                    assert_eq!(sender_device, Some(DeviceId::new("ALICEDEVICE")));
                    assert_eq!(room_key, RoomKeyId::new(session));
                    sender_master_key
                }
                other => panic!("{other:?}"),
            }
        };
        let alice = owned_user_id!("@alice:hs1.usir.test");
        let carol = owned_user_id!("@carol:hs1.usir.test");
        let mut expected = MasterKey::new(master_key.to_base64());
        for new_identity in [false, true] {
            let mut devices = vec![(carol.clone(), DeviceKey::new("curve"), "carol's")];
            devices.push((alice.clone(), DeviceKey::new("another"), "of another device"));
            if new_identity {
                devices.push((alice.clone(), DeviceKey::new("curve"), "the new one"));
                expected = MasterKey::new("the new one");
            }
            senders.devices = devices
                .into_iter()
                .map(|(user, key, master_key)| ((user, key), MasterKey::new(master_key)))
                .collect();
            let of = |sender: &OwnedUserId, session, in_room| named(&senders, sender.clone(), session, in_room);
            assert_eq!(of(&alice, "session", &room), Some(expected.clone()));
            assert_eq!(of(&alice, "another", &room), None, "a session of nobody known");
            let elsewhere = owned_room_id!("!b:hs1.usir.test");
            assert_eq!(of(&alice, "session", &elsewhere), None, "a session of another room");
            assert_eq!(
                of(&carol, "session", &room),
                None,
                "the server put another name on the message"
            );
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
        let got = room_event(&room, &event, &Senders::default()).expect("readable");
        assert_eq!(got.room_id, RoomId::new("!room:hs1.usir.test"));
        assert_eq!(got.event_id, EventId::new("$event"));
        assert_eq!(got.state_key.as_deref(), Some("k"));
        assert_eq!(got.origin_server_ts, Timestamp::from_millis(1_767_225_600_000));
        assert_eq!(got.content, json!({ "v": 1 }));
        assert_eq!(got.encryption, EventEncryption::Plain);
    }

    /// Any server can give its messages any time.
    #[test]
    fn events_are_from_a_time_that_has_a_date() {
        let room = owned_room_id!("!room:hs1.usir.test");
        let most = (1_i64 << 53) - 1;
        for (says, taken) in [(-most, Timestamp::UNIX_EPOCH), (most, Timestamp::LAST_DATE)] {
            let mut event = sent("$event", "m.room.message", None);
            event["origin_server_ts"] = json!(says);
            let event = TimelineEvent::from_plaintext(raw(event));
            let got = room_event(&room, &event, &Senders::default()).expect("readable");
            assert_eq!(got.origin_server_ts, taken);
        }
    }

    #[test]
    fn own_messages_keep_the_id_they_were_sent_under() {
        for (unsigned, id) in [
            (json!({ "age": 1, "transaction_id": "m1" }), Some("m1")),
            (json!({ "age": 1 }), None),
        ] {
            let mut json = sent("$own", "m.room.encrypted", None);
            json["unsigned"] = unsigned;
            let event = event_fields(RoomId::new("!r"), &json, EventEncryption::UnableToDecrypt).expect("an event");
            assert_eq!(event.sent_as, id.map(MessageId::new));
            // The same when it is tried once more.
            let again: Value = sealed(&event).expect("JSON").deserialize_as_unchecked().expect("JSON");
            assert_eq!(again["unsigned"]["transaction_id"].as_str(), id);
        }
    }

    #[test]
    fn state_events_say_what_they_replaced() {
        let room = owned_room_id!("!room:hs1.usir.test");
        let replaces = |unsigned: Value| {
            let mut event = sent("$event", "m.room.member", Some("@alice:hs1.usir.test"));
            event["unsigned"] = unsigned;
            let event = TimelineEvent::from_plaintext(raw(event));
            let got = room_event(&room, &event, &Senders::default());
            got.expect("readable").replaces
        };
        let before = |content: Option<Value>| {
            let event_id = EventId::new("$before");
            Some(ReplacedState { event_id, content })
        };
        let content = json!({ "membership": "invite" });
        assert_eq!(
            replaces(json!({ "replaces_state": "$before", "prev_content": content })),
            before(Some(content.clone()))
        );
        assert_eq!(replaces(json!({ "replaces_state": "$before" })), before(None));
        assert_eq!(replaces(json!({ "prev_content": content })), None, "the first one");
    }

    /// Only the server can say what the state of a room is. A member writes
    /// what they like into an encrypted message, and the SDK passes it on.
    #[test]
    fn encrypted_messages_are_no_state_events() {
        let room = owned_room_id!("!room:hs1.usir.test");
        let mut event = sent("$event", "m.room.member", Some("@bob:hs1.usir.test"));
        event["content"] = json!({ "membership": "leave" });
        event["unsigned"] = json!({ "replaces_state": "$before", "prev_content": { "membership": "join" } });
        let decrypted = TimelineEvent::from_decrypted(
            DecryptedRoomEvent {
                event: raw(event.clone()),
                encryption_info: Arc::new(olm_info()),
                unsigned_encryption_info: None,
            },
            None,
        );
        let info = UnableToDecryptInfo {
            session_id: None,
            reason: UnableToDecryptReason::MissingMegolmSession { withheld_code: None },
        };
        for event in [decrypted, TimelineEvent::from_utd(raw(event), info)] {
            let got = room_event(&room, &event, &Senders::default()).expect("readable");
            assert_ne!(got.encryption, EventEncryption::Plain);
            assert_eq!((got.state_key, got.replaces), (None, None));
        }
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
        let got = room_event(&room, &event, &Senders::default()).expect("readable");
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
        assert_eq!(room_event(&room, &event, &Senders::default()), None);
    }

    #[test]
    fn only_decrypted_messages_of_our_own_types_reach_callers() {
        let nobody = Senders::default();
        assert_eq!(
            to_device_event(&ping(), &nobody),
            Some(ToDeviceEvent {
                sender: UserId::new("@alice:hs1.usir.test"),
                sender_device: Some(DeviceId::new("ALICEDEVICE")),
                sender_key: Some(DeviceKey::new("curve")),
                sender_master_key: None,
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
        assert_eq!(to_device_event(&room_key, &nobody), None);
        assert!(olm_sender(&room_key).is_none());

        let plain = ProcessedToDeviceEvent::PlainText(raw(json!({
            "type": "org.usir.test.ping",
            "sender": "@mallory:hs1.usir.test",
            "content": { "n": 2 },
        })));
        assert_eq!(to_device_event(&plain, &nobody), None);
    }

    /// The device ID that a message goes by says nothing about whose it is.
    #[test]
    fn to_device_messages_name_the_master_key_behind_their_device_key() {
        let alice = owned_user_id!("@alice:hs1.usir.test");
        let master_key = MasterKey::new("master");
        let signer_of = |user: OwnedUserId, key: &str| {
            let mut senders = Senders::default();
            senders.devices.insert((user, DeviceKey::new(key)), master_key.clone());
            to_device_event(&ping(), &senders).expect("passed on").sender_master_key
        };
        assert_eq!(signer_of(alice.clone(), "curve"), Some(master_key.clone()));
        assert_eq!(signer_of(alice, "the key of the real device"), None);
        assert_eq!(signer_of(owned_user_id!("@carol:hs1.usir.test"), "curve"), None);

        let sender = olm_sender(&ping()).expect("passed on");
        assert_eq!(
            (sender.user.as_str(), sender.key.as_str()),
            ("@alice:hs1.usir.test", "curve")
        );
        assert!(sender.device.is_none(), "the message brings no keys along");
    }

    #[test]
    fn listed_types_come_only_unencrypted() {
        let closed = usir_types::matrix::PLAIN_TO_DEVICE_TYPES[0];
        let plain = ProcessedToDeviceEvent::PlainText(raw(json!({
            "type": closed,
            "sender": "@usir-service:hs1.usir.test",
            "content": { "v": 1, "outcome": "refused" },
        })));
        let nobody = Senders::default();
        let got = to_device_event(&plain, &nobody).expect("passed on");
        assert_eq!(
            got,
            ToDeviceEvent {
                sender: UserId::new("@usir-service:hs1.usir.test"),
                sender_device: None,
                sender_key: None,
                sender_master_key: None,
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
        assert_eq!(
            to_device_event(&encrypted, &nobody),
            None,
            "listed types only unencrypted"
        );

        let without_sender = ProcessedToDeviceEvent::PlainText(raw(json!({
            "type": closed,
            "content": {},
        })));
        assert_eq!(to_device_event(&without_sender, &nobody), None);
    }
}
