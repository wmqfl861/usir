// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix events of direct chats besides the messages (C4,
//! `contracts/events/dm/`): the marker of the room, the request, the peer
//! record.
//!
//! Reading is strict about what a field means and lenient about what is new:
//! fields of a later version are ignored, a field with another type makes the
//! event malformed, and a malformed event is dropped.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_types::identity::ChainEnd;
use usir_types::matrix::{CreateRoom, StateEvent};
use usir_types::{Result, RoomId, UserId, UsirError};

use crate::chat::Registration;

/// The state event that marks a direct-chat room, written by its creator.
pub const MARKER: &str = "org.usir.dm";
/// The request for a direct chat, an encrypted to-device message.
pub const REQUEST: &str = "org.usir.dm.request";
/// The peer record, sealed, in the account data of the room.
pub const PEER_RECORD: &str = "org.usir.dm.peer";
/// The purpose that seals a peer record (`sealed-record.md`).
pub const PEER_RECORD_CTX: &str = "usir:dm-peer:v1";

/// The longest note of a request, in characters.
pub const MAX_NOTE_CHARS: usize = 500;

/// The version of the events this app writes.
const VERSION: u64 = 1;

/// A community: the server it was created on and the room ID of its space.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CommunityRef {
    /// The community's server.
    pub server_name: String,
    /// Its space.
    pub space_id: RoomId,
}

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

/// What a request says ([`REQUEST`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The room the requester created and invited the account to.
    pub room_id: RoomId,
    /// The note, plain text.
    pub note: Option<String>,
    /// The community in whose member list the requester says it found the
    /// account.
    pub source: Option<CommunityRef>,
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
            note: Option<String>,
            #[serde(default)]
            source: Option<CommunityRef>,
        }
        let malformed = || UsirError::invalid_input("malformed org.usir.dm.request");
        let wire = Wire::deserialize(content).map_err(|_| malformed())?;
        let note_fits = wire.note.as_deref().is_none_or(note_fits);
        if wire.v < VERSION || !wire.room_id.as_str().starts_with('!') || !note_fits {
            return Err(malformed());
        }
        Ok(Self {
            room_id: wire.room_id,
            note: wire.note.filter(|note| !note.trim().is_empty()),
            source: wire.source,
        })
    }
}

/// Whether `note` is short enough for a request.
pub fn note_fits(note: &str) -> bool {
    note.chars().count() <= MAX_NOTE_CHARS
}

/// The `source` of every peer record: the user confirmed the peer, by starting
/// or accepting the chat or when asked about a changed identity. No other
/// registration is written.
const CONFIRMED: &str = "confirmed";

/// The peer record before it is sealed ([`PEER_RECORD`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PeerRecord {
    v: u64,
    room_id: RoomId,
    peer: UserId,
    /// In base64url, as every key of C4; Matrix and C2 write the same bytes
    /// in the standard alphabet.
    peer_master_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    chain_end: Option<ChainEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    declaration_ts: Option<i64>,
    source: &'static str,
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
            source: CONFIRMED,
            updated_ts: registration.updated.as_millis(),
        }
    }

    /// The JSON to seal.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("the record serializes")
    }
}
