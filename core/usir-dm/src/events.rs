// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix events of direct chats besides the messages and their receipts
//! (C4, `contracts/events/dm/`): the marker of the room, the request, the
//! delivery settings, the peer record.
//!
//! Reading is strict about what a field means and lenient about what is new:
//! fields of a later version are ignored, a field with another type makes the
//! event malformed, and a malformed event is dropped.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_types::error_codes::USIR_GOVERNANCE_SERVER_BLOCKED;
use usir_types::identity::{ChainEnd, RecordedIdentity};
use usir_types::matrix::{CreateRoom, StateEvent};
use usir_types::{CommunityRef, MasterKey, MessageId, Result, RoomId, Timestamp, UserId, UsirError};

use crate::chat::Registration;
use crate::delivery::is_uuid_v7;
use crate::frame;

/// The state event that marks a direct-chat room, written by its creator.
pub const MARKER: &str = "org.usir.dm";
/// The request for a direct chat, an encrypted to-device message.
pub const REQUEST: &str = "org.usir.dm.request";
/// The delivery settings of one side, an encrypted to-device message.
pub const POLICY: &str = "org.usir.dm.policy";
/// The receipt for messages that came through the server, an encrypted
/// to-device message.
pub const RECEIPT: &str = "org.usir.dm.ack";
/// That the user took a message back, an encrypted to-device message.
pub const RECALL: &str = "org.usir.dm.recall";
/// The peer record, sealed, in the account data of the room.
pub const PEER_RECORD: &str = "org.usir.dm.peer";
/// The purpose that seals a peer record (`sealed-record.md`).
pub const PEER_RECORD_CTX: &str = "usir:dm-peer:v1";

/// The field of a member event with which a server says why it acted on the
/// membership (`field.org.usir.cause`).
const CAUSE: &str = "org.usir.cause";
/// The field that the creation of every room of a community has
/// (`field.org.usir.origin`).
const ORIGIN: &str = "org.usir.origin";

/// The longest note of a request, in characters.
pub const MAX_NOTE_CHARS: usize = 500;

/// The version of the events this app writes.
const VERSION: u64 = 1;

/// The room of a direct chat with `peer`, in the shape every U社 server
/// requires of one (`usir_synapse/dm/template.py`).
pub fn chat_room(peer: &UserId) -> CreateRoom {
    CreateRoom {
        encrypted: true,
        invite: vec![peer.clone()],
        is_direct: true,
        initial_state: vec![StateEvent::new(MARKER, json!({ "v": VERSION }))],
        ..CreateRoom::default()
    }
}

/// Whether the content that a room was created with is that of a space, or of
/// another room of a community.
pub(crate) fn is_of_community(creation: &Value) -> bool {
    ["type", ORIGIN].iter().any(|field| creation.get(field).is_some())
}

/// The note of a request. Once the other account accepted, it is the first
/// message of the chat on both phones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The ID that it has as a message.
    pub id: MessageId,
    /// Its clock as a message: when the requester's phone wrote it.
    pub clock: Timestamp,
    /// Plain text of at most [`MAX_NOTE_CHARS`] characters.
    pub text: String,
}

/// What a request says ([`REQUEST`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The room the requester created and invited the account to.
    pub room_id: RoomId,
    /// The note, when the requester wrote one.
    pub note: Option<Note>,
    /// The community in whose member list the requester says it found the
    /// account.
    pub source: Option<CommunityRef>,
    /// The requester's delivery settings: once the account accepted, it can
    /// write through the server while the requester is offline.
    pub policy: Option<Policy>,
}

impl Request {
    /// The content of the event.
    pub fn to_content(&self) -> Value {
        let mut content = json!({ "v": VERSION, "room_id": self.room_id });
        if let Some(note) = &self.note {
            content["note"] = json!(note);
        }
        if let Some(source) = &self.source {
            content["source"] = json!(source);
        }
        if let Some(policy) = &self.policy {
            content["policy"] = json!(policy);
        }
        content
    }

    /// Reads the content of the event. Fails with
    /// `USIR_CLIENT_INVALID_INPUT` for a malformed one.
    pub fn from_content(content: &Value) -> Result<Self> {
        #[derive(Deserialize)]
        struct Wire {
            v: u64,
            room_id: RoomId,
            #[serde(default)]
            note: Option<Note>,
            #[serde(default)]
            source: Option<CommunityRef>,
            #[serde(default)]
            policy: Option<Policy>,
        }
        let malformed = || UsirError::invalid_input("malformed org.usir.dm.request");
        let wire = Wire::deserialize(content).map_err(|_| malformed())?;
        let note_fits = wire
            .note
            .as_ref()
            .is_none_or(|note| is_uuid_v7(note.id.as_str()) && is_clock(note.clock) && note_fits(&note.text));
        let policy_fits = wire.policy.as_ref().is_none_or(|policy| is_clock(policy.clock));
        if wire.v < VERSION || !wire.room_id.as_str().starts_with('!') || !note_fits || !policy_fits {
            return Err(malformed());
        }
        Ok(Self {
            room_id: wire.room_id,
            note: wire.note.filter(|note| !note.text.trim().is_empty()),
            source: wire.source,
            policy: wire.policy,
        })
    }
}

/// Whether `note` is short enough for a request.
pub fn note_fits(note: &str) -> bool {
    note.chars().count() <= MAX_NOTE_CHARS
}

/// The delivery settings of one side of a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// No message of the chat goes through the server.
    pub never_server: bool,
    /// The network address of this side stays hidden from the other.
    pub hide_ip: bool,
    /// Names this version of the settings: later than every earlier one, and
    /// no earlier than the time of the change.
    pub clock: Timestamp,
}

impl Policy {
    /// The same for the channel between the phones (C5).
    pub(crate) fn to_frame(&self) -> frame::Policy {
        frame::Policy {
            never_server: self.never_server,
            hide_ip: self.hide_ip,
            clock: u64::try_from(self.clock.as_millis()).unwrap_or_default(),
        }
    }

    /// The settings that came over the channel; `None` for a clock that no
    /// settings have.
    pub(crate) fn from_frame(told: &frame::Policy) -> Option<Self> {
        let clock = Timestamp::from_millis(i64::try_from(told.clock).ok()?);
        is_clock(clock).then_some(Self {
            never_server: told.never_server,
            hide_ip: told.hide_ip,
            clock,
        })
    }
}

/// Whether the member event with this `content` says that a server ended the
/// chat because its operator has blocked the server of the other account. That
/// is the server of whoever sent the event: it does so in the name of its own
/// account.
pub(crate) fn is_server_blocked(content: &Value) -> bool {
    let cause = &content[CAUSE];
    let says_so = cause["error"]["errcode"] == USIR_GOVERNANCE_SERVER_BLOCKED;
    content["membership"] == "leave" && cause["v"].as_u64() >= Some(VERSION) && says_so
}

/// Integers in JSON stay below 2^53.
const MAX_CLOCK: i64 = (1 << 53) - 1;

fn is_clock(clock: Timestamp) -> bool {
    (0..=MAX_CLOCK).contains(&clock.as_millis())
}

/// The clock of settings that change at `now` and come after a version with
/// the clock `before`.
pub(crate) fn clock_after(before: Timestamp, now: Timestamp) -> Timestamp {
    let next = before.as_millis().saturating_add(1).max(now.as_millis());
    Timestamp::from_millis(next.min(MAX_CLOCK))
}

/// What a settings message says ([`POLICY`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyMessage {
    /// The room of the chat.
    pub room_id: RoomId,
    /// The sender's settings.
    pub policy: Policy,
    /// The clock of the receiver's settings as the sender has them; `None`
    /// when it has none. The receiver sends its settings again when this is
    /// not their clock.
    pub have: Option<Timestamp>,
}

impl PolicyMessage {
    /// The content of the event.
    pub fn to_content(&self) -> Value {
        let mut content = json!({
            "v": VERSION,
            "room_id": self.room_id,
            "never_server": self.policy.never_server,
            "hide_ip": self.policy.hide_ip,
            "clock": self.policy.clock,
        });
        if let Some(have) = self.have {
            content["have"] = json!(have);
        }
        content
    }

    /// Reads the content of the event. Fails with
    /// `USIR_CLIENT_INVALID_INPUT` for a malformed one.
    pub fn from_content(content: &Value) -> Result<Self> {
        #[derive(Deserialize)]
        struct Wire {
            v: u64,
            room_id: RoomId,
            #[serde(flatten)]
            policy: Policy,
            #[serde(default)]
            have: Option<Timestamp>,
        }
        let malformed = || UsirError::invalid_input("malformed org.usir.dm.policy");
        let wire = Wire::deserialize(content).map_err(|_| malformed())?;
        if wire.v < VERSION || !is_clock(wire.policy.clock) || !wire.have.is_none_or(is_clock) {
            return Err(malformed());
        }
        Ok(Self {
            room_id: wire.room_id,
            policy: wire.policy,
            have: wire.have,
        })
    }
}

/// The `source` of every peer record: the user confirmed the peer, by starting
/// or accepting the chat or when asked about its identity. No other
/// registration is written.
const CONFIRMED: &str = "confirmed";

/// The peer record before it is sealed ([`PEER_RECORD`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRecord {
    v: u64,
    room_id: RoomId,
    peer: UserId,
    /// In base64url, as every key of C4; Matrix and C2 write the same bytes
    /// in the standard alphabet.
    peer_master_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chain_end: Option<ChainEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    declaration_ts: Option<i64>,
    source: String,
    /// `true` when the user met the peer or confirmed this very identity when
    /// asked, and `null` otherwise. Both are as long as the other: the server
    /// sees how long the sealed record is, and does not learn from that whom
    /// the user confirmed.
    #[serde(default)]
    identity_confirmed: Option<bool>,
    updated_ts: i64,
}

impl PeerRecord {
    /// The record of the chat with `peer` in `room_id`, as this phone
    /// registered it.
    pub(crate) fn new(room_id: RoomId, peer: UserId, registration: &Registration) -> Self {
        let (chain_end, declaration_ts) = registration.declared.clone().unzip();
        Self {
            v: VERSION,
            room_id,
            peer,
            peer_master_key: registration.master_key.as_str().replace('+', "-").replace('/', "_"),
            chain_end,
            declaration_ts,
            source: CONFIRMED.to_owned(),
            identity_confirmed: registration.confirmed.then_some(true),
            updated_ts: registration.updated.as_millis(),
        }
    }

    /// The JSON to seal.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("the record serializes")
    }

    /// Whether a later version of the app wrote `record`, whose fields may
    /// mean something else.
    pub(crate) fn is_newer(record: &Value) -> bool {
        record["v"].as_u64() > Some(VERSION)
    }

    /// Reads the record of the chat in `room` after it was opened. `None` for
    /// a malformed one, and for one that says nothing: whose registration was
    /// taken from the members of the room and that no user confirmed. No
    /// current version writes such a one.
    pub(crate) fn from_value(room: &RoomId, record: &Value) -> Option<Self> {
        let record = Self::deserialize(record).ok()?;
        let is_account = |user: &UserId| {
            let has = |part: Option<&str>| part.is_some_and(|part| !part.is_empty());
            has(user.localpart()) && has(user.server_name())
        };
        let fits = record.v == VERSION
            && record.room_id == *room
            && is_account(&record.peer)
            && is_key(&record.peer_master_key)
            && record.chain_end.is_some() == record.declaration_ts.is_some()
            && record.source == CONFIRMED
            && is_clock(Timestamp::from_millis(record.updated_ts));
        fits.then_some(record)
    }

    /// The account that is the peer.
    pub(crate) fn peer(&self) -> &UserId {
        &self.peer
    }

    /// The registration that it keeps.
    pub(crate) fn registration(&self) -> Registration {
        Registration {
            master_key: MasterKey::new(self.peer_master_key.replace('-', "+").replace('_', "/")),
            declared: self.chain_end.clone().zip(self.declaration_ts),
            confirmed: self.identity_confirmed == Some(true),
            updated: Timestamp::from_millis(self.updated_ts),
        }
    }

    /// What it says about a key identity that had declared itself; `None` for
    /// any other peer.
    pub(crate) fn recorded_identity(&self) -> Option<RecordedIdentity> {
        let registration = self.registration();
        let (chain_end, declaration_ts) = registration.declared?;
        Some(RecordedIdentity {
            master_key: registration.master_key,
            chain_end,
            declaration_ts,
            updated_ts: self.updated_ts,
        })
    }

    /// Whether `ours` takes the place of this record on the server: it says
    /// something else, and is not from before it.
    pub(crate) fn gives_way_to(&self, ours: &Self) -> bool {
        self != ours && self.updated_ts <= ours.updated_ts
    }
}

/// Whether `text` is the base64url of the 32 bytes of a key.
fn is_key(text: &str) -> bool {
    let is_letter = |letter: u8| letter.is_ascii_alphanumeric() || letter == b'-' || letter == b'_';
    // The last letter has bits to spare, which are zero.
    let ends_well = text.ends_with(|letter| "AEIMQUYcgkosw048".contains(letter));
    text.len() == 43 && text.bytes().all(is_letter) && ends_well
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples of the C4 schemas read and write back unchanged, so this
    /// code and the schemas say the same.
    #[test]
    fn contract_examples_round_trip() {
        for event_type in [REQUEST, POLICY] {
            let again = |content| match event_type {
                REQUEST => Request::from_content(content).map(|request| request.to_content()),
                _ => PolicyMessage::from_content(content).map(|message| message.to_content()),
            };
            let path = format!(
                "{}/../../contracts/events/dm/{event_type}.schema.json",
                env!("CARGO_MANIFEST_DIR")
            );
            let schema: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let examples = schema["examples"].as_array().unwrap();
            assert_eq!(examples.len(), 2, "{event_type}");
            for example in examples {
                assert_eq!(again(example).as_ref(), Ok(example), "{event_type}");
            }
        }
    }

    /// The first example of the schema before it is sealed is of a peer that
    /// the user confirmed, and the second one of what no version writes any
    /// more.
    #[test]
    fn a_peer_record_says_whom_the_user_confirmed() {
        let schema = include_str!("../../../contracts/events/dm/org.usir.dm.peer.schema.json");
        let schema: Value = serde_json::from_str(schema).unwrap();
        let examples = schema["x-usir"]["plaintext_examples"].as_array().unwrap();
        let [confirmed, of_the_members] = &examples[..] else {
            panic!("other examples: {examples:?}")
        };
        let room = RoomId::new(confirmed["room_id"].as_str().unwrap());
        assert_eq!(PeerRecord::from_value(&room, of_the_members), None);
        let record = PeerRecord::from_value(&room, confirmed).unwrap();
        assert_eq!(record.peer().as_str(), confirmed["peer"]);
        let registration = record.registration();
        let key = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
        assert_eq!(registration.master_key, MasterKey::new(key));
        assert!(!registration.confirmed, "written by a version that did not say");
        assert_eq!(json!(registration.updated), confirmed["updated_ts"]);
        let (end, ts) = registration.declared.clone().unwrap();
        assert_eq!(
            (json!(end), json!(ts)),
            (confirmed["chain_end"].clone(), confirmed["declaration_ts"].clone())
        );

        // What this version writes says it, and is as long either way.
        let written = |confirmed| {
            let registration = Registration {
                confirmed,
                ..registration.clone()
            };
            let record = PeerRecord::new(room.clone(), record.peer().clone(), &registration);
            let value = record.to_value();
            assert_eq!(PeerRecord::from_value(&room, &value), Some(record.clone()));
            assert_eq!(record.registration(), registration);
            value
        };
        let (asked, unasked) = (written(true), written(false));
        assert_eq!(asked["identity_confirmed"], true);
        assert_eq!(asked.to_string().len(), unasked.to_string().len());
        let mut expected = confirmed.clone();
        expected["identity_confirmed"] = Value::Null;
        assert_eq!(unasked, expected);
    }

    #[test]
    fn a_peer_record_that_the_schema_excludes_says_nothing() {
        let room = RoomId::new("!room:s");
        let key = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
        let end = json!({ "length": 1, "key": key });
        let record = json!({
            "v": 1,
            "room_id": room,
            "peer": "@peer:s",
            "peer_master_key": key,
            "source": "confirmed",
            "updated_ts": 5,
        });
        assert!(PeerRecord::from_value(&room, &record).is_some());
        for (field, value) in [
            ("v", json!(0)),
            ("v", json!(2)),
            ("room_id", json!("!other:s")),
            ("peer", json!("peer")),
            ("peer", json!("@:s")),
            ("peer", json!("@peer:")),
            ("peer_master_key", json!(key[1..])),
            ("peer_master_key", json!(key.replace("Hh8", "Hh9"))),
            ("peer_master_key", json!(key.replace('E', "+"))),
            ("chain_end", end.clone()),
            ("declaration_ts", json!(5)),
            ("source", json!("somebody")),
            ("updated_ts", json!(-1)),
            ("updated_ts", json!(MAX_CLOCK + 1)),
        ] {
            let mut other = record.clone();
            other[field] = value.clone();
            assert_eq!(PeerRecord::from_value(&room, &other), None, "{field}: {value}");
        }
        for field in ["v", "room_id", "peer", "peer_master_key", "source", "updated_ts"] {
            let mut other = record.clone();
            other.as_object_mut().unwrap().remove(field);
            assert_eq!(PeerRecord::from_value(&room, &other), None, "{field}");
        }
        let mut of_a_key_identity = record.clone();
        (of_a_key_identity["chain_end"], of_a_key_identity["declaration_ts"]) = (end, json!(5));
        assert!(PeerRecord::from_value(&room, &of_a_key_identity).is_some());

        assert!(!PeerRecord::is_newer(&record));
        let mut newer = record;
        newer["v"] = json!(2);
        assert!(PeerRecord::is_newer(&newer));
    }

    #[test]
    fn a_server_says_why_it_ended_a_chat() {
        let schema = include_str!("../../../contracts/events/community/field.org.usir.cause.schema.json");
        let schema: Value = serde_json::from_str(schema).unwrap();
        let leave = |cause: &Value| json!({ "membership": "leave", CAUSE: cause });
        let examples = schema["examples"].as_array().unwrap().iter();
        let (blocked, others): (Vec<_>, Vec<_>) = examples.partition(|cause| is_server_blocked(&leave(cause)));
        let [blocked] = blocked[..] else {
            panic!("one of the examples is the block of a server: {blocked:?}")
        };
        assert_eq!(blocked["error"]["errcode"], USIR_GOVERNANCE_SERVER_BLOCKED);
        assert!(!others.is_empty());

        let mut later = blocked.clone();
        later["v"] = json!(VERSION + 1);
        assert!(is_server_blocked(&leave(&later)));
        later["v"] = json!("1");
        assert!(!is_server_blocked(&leave(&later)));
        assert!(!is_server_blocked(&json!({ "membership": "join", CAUSE: blocked })));
        assert!(!is_server_blocked(&json!({ "membership": "leave" })));
    }

    #[test]
    fn numbers_that_the_schemas_exclude_are_refused() {
        let policy = json!({ "never_server": true, "hide_ip": false, "clock": MAX_CLOCK });
        let note = json!({ "id": "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e", "clock": MAX_CLOCK, "text": "Hi" });
        let request = json!({ "v": 1, "room_id": "!1:s", "note": note, "policy": policy });
        assert!(Request::from_content(&request).is_ok());
        let mut message = policy;
        for (key, value) in [("v", json!(1)), ("room_id", json!("!1:s")), ("have", json!(MAX_CLOCK))] {
            message[key] = value;
        }
        assert!(PolicyMessage::from_content(&message).is_ok());

        for clock in [-1, MAX_CLOCK + 1] {
            for part in ["policy", "note"] {
                let mut other = request.clone();
                other[part]["clock"] = json!(clock);
                assert!(Request::from_content(&other).is_err(), "{part}: {clock}");
            }
            for key in ["clock", "have"] {
                let mut other = message.clone();
                other[key] = json!(clock);
                assert!(PolicyMessage::from_content(&other).is_err(), "{key}: {clock}");
            }
        }
        message["v"] = json!(0);
        assert!(PolicyMessage::from_content(&message).is_err());

        let last = MAX_CLOCK.unsigned_abs();
        for (clock, counts) in [(0, true), (last, true), (last + 1, false), (u64::MAX, false)] {
            let told = frame::Policy {
                never_server: true,
                hide_ip: false,
                clock,
            };
            assert_eq!(Policy::from_frame(&told).is_some(), counts, "{clock} over a channel");
        }
    }

    #[test]
    fn a_note_that_the_schema_excludes_is_refused() {
        let id = "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e";
        let parse = |note: &Value| Request::from_content(&json!({ "v": 1, "room_id": "!1:s", "note": note }));
        let longest = "你".repeat(MAX_NOTE_CHARS);
        let note = json!({ "id": id, "clock": 5, "text": longest });
        assert_eq!(parse(&note).unwrap().note.unwrap().text, longest);
        for (part, value) in [
            ("id", json!("m")),
            ("id", json!(id.replace("-7a3b-", "-4a3b-"))),
            ("id", Value::Null),
            ("clock", Value::Null),
            ("text", json!(longest + "你")),
            ("text", Value::Null),
        ] {
            let mut other = note.clone();
            other[part] = value.clone();
            assert!(parse(&other).is_err(), "{part}: {value}");
        }
        assert!(parse(&json!("Hi")).is_err());
    }

    #[test]
    fn a_change_is_later_than_every_earlier_one() {
        let at = Timestamp::from_millis;
        assert_eq!(clock_after(at(5), at(9)), at(9));
        assert_eq!(clock_after(at(5), at(5)), at(6));
        assert_eq!(clock_after(at(5), at(3)), at(6));
        assert_eq!(clock_after(at(MAX_CLOCK), at(9)), at(MAX_CLOCK), "as far as JSON goes");
    }
}
