// SPDX-License-Identifier: AGPL-3.0-only

//! The rooms of which this device has room keys.
//!
//! matrix-sdk reads the room keys of one room, or all there are at once, and
//! its store says of a key only by a hash which room it is of. All at once
//! they take 4 KB each in the memory of a phone, and in busy communities an
//! account gets tens of thousands of them in a year. So the store has a note of
//! the rooms as well, and who wants all keys reads them room by room
//! ([`crate::room_keys::export_all`]).

use std::collections::BTreeSet;

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk_base::crypto::olm::InboundGroupSession;
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};

/// The custom value of the crypto store that is the note.
const STORE_KEY: &str = "org.usir.key_rooms";

/// The rooms in the note, once it was read. The lock is for changing it.
#[derive(Debug, Default)]
pub(crate) struct KeyRooms(AsyncMutex<Option<BTreeSet<OwnedRoomId>>>);

impl KeyRooms {
    /// Notes the rooms of `sessions`, which are about to be stored: not
    /// afterwards, because the app may end in between. A room without any key
    /// in the note does no harm.
    pub(crate) async fn note(
        &self,
        store: &DynCryptoStore,
        sessions: &[InboundGroupSession],
    ) -> Result<(), CryptoStoreError> {
        if sessions.is_empty() {
            return Ok(());
        }
        let mut noted = self.0.lock().await;
        let mut rooms = match &*noted {
            Some(rooms) if sessions.iter().all(|session| rooms.contains(session.room_id())) => return Ok(()),
            Some(rooms) => rooms.clone(),
            None => load(store).await?,
        };
        let before = rooms.len();
        rooms.extend(sessions.iter().map(|session| session.room_id().to_owned()));
        if rooms.len() > before {
            store.set_custom_value(STORE_KEY, serde_json::to_vec(&rooms)?).await?;
        }
        *noted = Some(rooms);
        Ok(())
    }
}

/// The rooms that `store` has noted, in order; none when nobody can read that.
pub(crate) async fn load(store: &DynCryptoStore) -> Result<BTreeSet<OwnedRoomId>, CryptoStoreError> {
    let bytes = store.get_custom_value(STORE_KEY).await?;
    let rooms = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Ok(rooms.unwrap_or_default())
}
