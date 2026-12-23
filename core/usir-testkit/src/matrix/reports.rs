// SPDX-License-Identifier: AGPL-3.0-only

//! What the server modules look up in a [`FakeMatrix`] for a report to the
//! operators (`usir_synapse/governance/reports.py` and `evidence.py`). For
//! `crate::server_api`.

use super::*;

/// An event as the server has it.
pub(crate) struct KeptEvent {
    pub(crate) sender: UserId,
    /// What it said is gone.
    pub(crate) deleted: bool,
    /// What opens it, if it is an encrypted message.
    pub(crate) key: Option<SecretBytes>,
}

impl FakeMatrix {
    /// The event `event` of `room`, if the server has it there.
    pub(crate) fn kept_event(&self, room: &RoomId, event: &EventId) -> Option<KeptEvent> {
        let server = self.lock();
        let room = server.rooms.get(room)?;
        let kept = &room.timeline[*room.positions.get(event)?];
        let key = |megolm: &Megolm| room.sessions[megolm.session].message_key(megolm.index);
        Some(KeptEvent {
            sender: kept.sender.clone(),
            deleted: !kept.deleted_by.is_empty(),
            key: kept.megolm.as_ref().map(key),
        })
    }

    /// Whether `room` belongs to the community whose space is `space`: it is
    /// the space, or a channel of it that the same account created. `None`
    /// when the server does not have the room.
    pub(crate) fn is_in_community(&self, room: &RoomId, space: &RoomId) -> Option<bool> {
        let server = self.lock();
        server.rooms.get(room)?;
        let marker = server.state_content(room, communities::CHANNEL, "");
        let named = marker.is_some_and(|marker| marker["space_id"] == json!(space));
        Some(room == space || (named && server.creators(room) == server.creators(space)))
    }

    /// Whether `room` is a direct chat of these two accounts: both are or
    /// were in it, or one invited the other, and it is no room of a
    /// community.
    pub(crate) fn is_chat_of(&self, room: &RoomId, accounts: [&UserId; 2]) -> bool {
        let server = self.lock();
        let of_a_community = [communities::CHANNEL, communities::SETTINGS]
            .into_iter()
            .any(|marker| server.state_content(room, marker, "").is_some());
        let members = server.rooms.get(room).map(|room| &room.members);
        let theirs = members.is_some_and(|members| accounts.iter().all(|account| members.contains_key(*account)));
        theirs && !of_a_community
    }
}
