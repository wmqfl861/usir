// SPDX-License-Identifier: AGPL-3.0-only

//! What the server modules look up in a [`FakeMatrix`] for a copy of what the
//! server keeps about an account (`usir_synapse/governance/own_data.py`). For
//! `crate::server_api`.

use super::*;

impl FakeMatrix {
    /// The rooms that `user` is or was in, and what they are there.
    pub(crate) fn rooms_of(&self, user: &UserId) -> Vec<(RoomId, Membership)> {
        let server = self.lock();
        let all = server.rooms.iter();
        all.filter_map(|(id, room)| Some((id.clone(), *room.members.get(user)?)))
            .collect()
    }

    /// The messages of `user` that the server can read, as C3 has them: room
    /// by room, the newest first. Deleting one says nothing.
    pub(crate) fn said_by(&self, user: &UserId) -> Vec<Value> {
        let server = self.lock();
        let mut said = Vec::new();
        for (id, room) in &server.rooms {
            let own = room.timeline.iter().rev().filter(|event| {
                let is_readable = event.state_key.is_none() && event.megolm.is_none();
                let is_said = event.event_type != REDACTION && event.deleted_by.is_empty();
                is_readable && is_said && event.sender == *user
            });
            said.extend(own.map(|event| {
                json!({
                    "room_id": id,
                    "event_id": event.event_id,
                    "type": event.event_type,
                    "sent_ts": event.origin_server_ts,
                    "content": event.content,
                })
            }));
        }
        said
    }
}
