// SPDX-License-Identifier: AGPL-3.0-only

//! The member lists that the SDK replaced as a whole
//! ([`usir_types::matrix::SyncItem::Members`]).
//!
//! It does so before a message whenever something may be missing in the list
//! it has, and no sync tells of that. By the new list goes who gets the room
//! key.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use matrix_sdk::Room;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk_base::RoomMembersUpdate;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::TryRecvError;

/// The rooms whose lists this device has asked for, each with what the SDK
/// says of its list since then.
#[derive(Default)]
pub(crate) struct Lists {
    rooms: Mutex<BTreeMap<OwnedRoomId, Receiver<RoomMembersUpdate>>>,
}

impl Lists {
    /// From now on [`Self::replaced`] tells when the list of `room` is
    /// replaced, whoever has the SDK do so. To be called before.
    pub(crate) fn watch(&self, room: &Room) {
        let mut rooms = self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        rooms
            .entry(room.room_id().to_owned())
            .or_insert_with(|| room.room_member_updates_sender.subscribe());
    }

    /// The rooms whose list was replaced since the last call.
    pub(crate) fn replaced(&self) -> Vec<OwnedRoomId> {
        let mut rooms = self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        let rooms = rooms.iter_mut();
        rooms
            .filter_map(|(room, updates)| is_replaced(updates).then(|| room.clone()))
            .collect()
    }
}

/// Whether one of the `updates` until now was the whole list. The SDK keeps
/// only the last few, and one of those that it dropped may have been.
fn is_replaced(updates: &mut Receiver<RoomMembersUpdate>) -> bool {
    let mut replaced = false;
    loop {
        match updates.try_recv() {
            Ok(RoomMembersUpdate::FullReload) | Err(TryRecvError::Lagged(_)) => replaced = true,
            Ok(RoomMembersUpdate::Partial { .. }) => {}
            Err(TryRecvError::Empty | TryRecvError::Closed) => return replaced,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use tokio::sync::broadcast::channel;

    use super::*;

    #[test]
    fn only_a_whole_list_counts() {
        let (sender, mut updates) = channel(2);
        let some = || RoomMembersUpdate::Partial {
            user_ids: BTreeSet::new(),
            power_levels_changed: true,
        };
        assert!(!is_replaced(&mut updates));
        sender.send(some()).unwrap();
        assert!(!is_replaced(&mut updates));

        sender.send(RoomMembersUpdate::FullReload).unwrap();
        sender.send(some()).unwrap();
        assert!(is_replaced(&mut updates));
        assert!(!is_replaced(&mut updates), "once");

        // Nobody knows what the first of these was.
        for _ in 0..3 {
            sender.send(some()).unwrap();
        }
        assert!(is_replaced(&mut updates));
        assert!(!is_replaced(&mut updates));
    }
}
