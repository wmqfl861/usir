// SPDX-License-Identifier: AGPL-3.0-only

//! Which Megolm sessions the key bundle of a history invite holds
//! (`MatrixGateway::invite_with_history`, issue #214): the sessions this
//! device has seen used at or after the caller's cutoff.
//!
//! matrix-sdk 0.20 builds the bundle from every session of the room in the
//! crypto store (`build_room_key_bundle`, through
//! `get_inbound_group_sessions_by_room_id`), so a bundle grows with the age
//! of the room: about 529 bytes a session, 5.5 MB a year in a busy channel
//! (verification 05). The crypto store wrapper answers that query with the
//! sessions this module lets through, and with none outside a history
//! invite.
//!
//! For each session the crypto store keeps, as a custom value, the latest
//! time this device saw it used: the `origin_server_ts` of the encrypted
//! messages it got in a sync or fetched; for its own room keys, the time
//! it encrypted a message with them; and for a session it took from a key
//! bundle when it joined, the time it took it. Messages that used such a
//! session are older than that, so the cutoff keeps them as long as the
//! session itself. The last two go by the configured clock; without one
//! they get no time. Sessions from a key backup get no time either: the
//! SDK downloads the room's whole backup before it builds a bundle, and
//! those sessions would bring every old message back.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use usir_types::{Clock, Timestamp};

/// The cutoffs of the history invites in progress, and the clock for
/// sessions taken from key bundles.
pub(crate) struct History {
    clock: Option<Arc<dyn Clock>>,
    cutoffs: Mutex<HashMap<OwnedRoomId, Timestamp>>,
}

impl History {
    pub(crate) fn new(clock: Option<Arc<dyn Clock>>) -> Self {
        Self {
            clock,
            cutoffs: Mutex::new(HashMap::new()),
        }
    }

    fn cutoffs(&self) -> MutexGuard<'_, HashMap<OwnedRoomId, Timestamp>> {
        self.cutoffs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The cutoff of the history invite in progress in `room`; `None`
    /// outside one, when a key bundle gets no session at all.
    pub(crate) fn cutoff(&self, room: &RoomId) -> Option<Timestamp> {
        self.cutoffs().get(room).copied()
    }

    /// Lets key bundles of `room` hold the sessions seen used at or after
    /// `since`, until the guard is dropped.
    pub(crate) fn hand_over_since(self: &Arc<Self>, room: &RoomId, since: Timestamp) -> CutoffGuard {
        self.cutoffs().insert(room.to_owned(), since);
        CutoffGuard {
            history: Arc::clone(self),
            room: room.to_owned(),
        }
    }

    /// Now, for sessions taken from a key bundle; `None` without a clock,
    /// when they get no time and stay out of later bundles.
    pub(crate) fn now(&self) -> Option<Timestamp> {
        self.clock.as_ref().map(|clock| clock.now())
    }
}

/// Ends a history invite's cutoff when dropped, also when the invite fails
/// or is cancelled.
pub(crate) struct CutoffGuard {
    history: Arc<History>,
    room: OwnedRoomId,
}

impl Drop for CutoffGuard {
    fn drop(&mut self) {
        self.history.cutoffs().remove(&self.room);
    }
}

fn key(room: &RoomId, session_id: &str) -> String {
    format!("org.usir.session_seen|{room}|{session_id}")
}

/// When this device last saw `session_id` of `room` used.
pub(crate) async fn seen(
    store: &DynCryptoStore,
    room: &RoomId,
    session_id: &str,
) -> Result<Option<Timestamp>, CryptoStoreError> {
    let Some(bytes) = store.get_custom_value(&key(room, session_id)).await? else {
        return Ok(None);
    };
    Ok(<[u8; 8]>::try_from(bytes.as_slice())
        .ok()
        .map(|b| Timestamp::from_millis(i64::from_le_bytes(b))))
}

/// Records that this device saw `session_id` of `room` used at `at`,
/// unless it saw a later use already.
pub(crate) async fn note_used(
    store: &DynCryptoStore,
    room: &RoomId,
    session_id: &str,
    at: Timestamp,
) -> Result<(), CryptoStoreError> {
    if seen(store, room, session_id).await?.is_some_and(|known| known >= at) {
        return Ok(());
    }
    store
        .set_custom_value(&key(room, session_id), at.as_millis().to_le_bytes().to_vec())
        .await
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::room_id;
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};

    use super::*;

    #[test]
    fn cutoffs_last_as_long_as_the_guard() {
        let history = Arc::new(History::new(None));
        let room = room_id!("!r:s");
        assert_eq!(history.cutoff(room), None);
        {
            let _guard = history.hand_over_since(room, Timestamp::from_millis(5));
            assert_eq!(history.cutoff(room), Some(Timestamp::from_millis(5)));
        }
        assert_eq!(history.cutoff(room), None);
        assert_eq!(history.now(), None);
    }

    #[test]
    fn the_latest_use_counts() {
        usir_testkit::block_on(async {
            let store = MemoryStore::new().into_crypto_store();
            let room = room_id!("!r:s");
            assert_eq!(seen(&*store, room, "s1").await.unwrap(), None);
            note_used(&*store, room, "s1", Timestamp::from_millis(20))
                .await
                .unwrap();
            note_used(&*store, room, "s1", Timestamp::from_millis(10))
                .await
                .unwrap();
            assert_eq!(
                seen(&*store, room, "s1").await.unwrap(),
                Some(Timestamp::from_millis(20))
            );
            note_used(&*store, room, "s1", Timestamp::from_millis(30))
                .await
                .unwrap();
            assert_eq!(
                seen(&*store, room, "s1").await.unwrap(),
                Some(Timestamp::from_millis(30))
            );
            assert_eq!(seen(&*store, room_id!("!other:s"), "s1").await.unwrap(), None);
        });
    }
}
