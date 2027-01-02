// SPDX-License-Identifier: AGPL-3.0-only

//! Room keys that leave this device other than to the devices of a room, and
//! those that come from a file: the key of a reported message (ADR 0003),
//! and every room key for a backup file (C7 `backup.md`). Also who hears of
//! the room keys that this device gets.

use std::sync::{Arc, Mutex, PoisonError};

use futures::StreamExt;
use futures::channel::mpsc;
use futures::stream::{self, BoxStream};
use hkdf::Hkdf;
use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk_base::BaseClient;
use matrix_sdk_base::crypto::RoomKeyImportResult;
use matrix_sdk_base::crypto::olm::{Curve25519PublicKey, ExportedRoomKey, InboundGroupSession, SenderDataType};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use matrix_sdk_base::crypto::vodozemac::Ed25519PublicKey;
use matrix_sdk_base::crypto::vodozemac::megolm::ExportedSessionKey;
use serde_json::Value;
use sha2::Sha256;
use usir_types::crypto::RoomKeysImported;
use usir_types::matrix::codes;
use usir_types::{ErrorKind, Result, RoomId, RoomKeyId, SecretBytes, UsirError};
use zeroize::Zeroizing;

use crate::error::sdk;
use crate::history;
use crate::key_rooms::{self, KeyRooms};
use crate::recovery::store_error;

/// Where an exported session has its message index, its ratchet and its
/// public key: after the version byte, one after the other.
const INDEX: std::ops::Range<usize> = 1..5;
const RATCHET: std::ops::Range<usize> = 5..133;
const PUBLIC_KEY: std::ops::RangeFrom<usize> = 133..;

/// Room keys with their rooms.
pub(crate) type Keys = Vec<(RoomId, RoomKeyId)>;

/// Who wants to hear of the room keys that this device gets, and of those of
/// which it has learned whose they are
/// ([`usir_types::MatrixGateway::room_keys`]).
///
/// [`crate::stores::KeyRuleCryptoStore`] tells them: matrix-sdk stores a key
/// in both cases, but for one from a device that it knows already when only the
/// identity of the account is new. It has such a stream too, but that one
/// leaves out what a slow reader has not read in time.
#[derive(Default)]
pub(crate) struct Arrivals(Mutex<Vec<mpsc::UnboundedSender<Keys>>>);

impl Arrivals {
    pub(crate) fn subscribe(&self) -> BoxStream<'static, Keys> {
        let (listener, keys) = mpsc::unbounded();
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(listener);
        keys.boxed()
    }

    /// The keys `keys` are stored.
    pub(crate) fn tell(&self, keys: &Keys) {
        if keys.is_empty() {
            return;
        }
        let mut listeners = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        listeners.retain(|listener| listener.unbounded_send(keys.clone()).is_ok());
    }
}

/// What [`Arrivals::tell`] tells of `sessions`.
pub(crate) fn names(sessions: &[InboundGroupSession]) -> Keys {
    let name = |session: &InboundGroupSession| {
        (
            RoomId::new(session.room_id().as_str()),
            RoomKeyId::new(session.session_id()),
        )
    };
    sessions.iter().map(name).collect()
}

/// How many sessions of a device are read at once.
const AT_ONCE: usize = 50;

/// The sessions in `store`, of all rooms, that the device with the key
/// `device` sends with, as far as one of `kinds` says how well the store
/// knows the sender.
pub(crate) async fn of_device(
    store: &DynCryptoStore,
    device: Curve25519PublicKey,
    kinds: &[SenderDataType],
) -> std::result::Result<Vec<InboundGroupSession>, CryptoStoreError> {
    let mut sessions = Vec::new();
    for kind in kinds {
        let mut after = None;
        loop {
            let next = store
                .get_inbound_group_sessions_for_device_batch(device, *kind, after, AT_ONCE)
                .await?;
            let Some(last) = next.last() else {
                break;
            };
            after = Some(last.session_id().to_owned());
            sessions.extend(next);
        }
    }
    Ok(sessions)
}

/// Whether `session_id` is the ID of the session with the key `session_key`:
/// the public key that signs its messages, in unpadded base64.
///
/// matrix-sdk stores a room key from a file, a key backup or a key bundle
/// under whatever ID that gives. One under the ID of another session would
/// keep the real key of that session out for good, wherever it came from
/// later, and its messages could never be read.
pub(crate) fn is_its_id(session_id: &str, session_key: &ExportedSessionKey) -> bool {
    let export = Zeroizing::new(session_key.to_bytes());
    let public_key = export.get(PUBLIC_KEY).and_then(|key| <&[u8; 32]>::try_from(key).ok());
    public_key
        .and_then(|key| Ed25519PublicKey::from_slice(key).ok())
        .is_some_and(|key| key.to_base64() == session_id)
}

/// The key of the message that `session` encrypted at `index`
/// ([`usir_types::crypto::MessageKey::key`]): what Megolm's HKDF extracts from
/// the ratchet there. The ratchet itself decrypts every later message too, so
/// it does not leave this function.
pub(crate) async fn message_key(session: &InboundGroupSession, index: u32) -> Result<SecretBytes> {
    let export = Zeroizing::new(session.export_at_index(index).await.session_key.to_bytes());
    // matrix-sdk exports at the first index it knows when that is a later
    // one.
    if export.get(INDEX) != Some(&index.to_be_bytes()) {
        return Err(UsirError::new(
            ErrorKind::NotFound,
            codes::ROOM_KEY_INDEX_UNAVAILABLE,
            "this device knows the session only from a later message",
        ));
    }
    let ratchet = export
        .get(RATCHET)
        .ok_or_else(|| UsirError::internal("a Megolm session was exported in another format"))?;
    let (key, _) = Hkdf::<Sha256>::extract(None, ratchet);
    Ok(SecretBytes::new(key.to_vec()))
}

/// Every room key in `store`, each at the first index it is known from. They
/// are read room by room, as far as the stream is: `noted` has the rooms. After
/// an error the stream goes on where it was.
pub(crate) async fn export_all(
    store: Arc<DynCryptoStore>,
    noted: Arc<KeyRooms>,
) -> Result<BoxStream<'static, Result<Value>>> {
    let failed = |e| store_error("read the room keys", e);
    let counts = store.inbound_group_session_counts(None).await.map_err(failed)?;
    let rooms = key_rooms::load(store.as_ref()).await.map_err(failed)?;
    let all = AllKeys {
        store,
        noted,
        rooms: rooms.into_iter().collect(),
        at: 0,
        sessions: Vec::new(),
        missing: counts.total,
    };
    let exported = stream::unfold(all, async |mut all| {
        let next = all.next().await.map_err(|e| store_error("read the room keys", e));
        next.transpose().map(|next| (next, all))
    });
    Ok(exported.boxed())
}

/// Reads the room keys in a store.
struct AllKeys {
    store: Arc<DynCryptoStore>,
    noted: Arc<KeyRooms>,
    /// The rooms in the note, in order, and how many of them were read.
    rooms: Vec<OwnedRoomId>,
    at: usize,
    /// Those of the room read last that are still to come.
    sessions: Vec<InboundGroupSession>,
    /// How many of those that were there at first have not been read.
    missing: usize,
}

impl AllKeys {
    async fn next(&mut self) -> Result<Option<Value>, CryptoStoreError> {
        loop {
            while let Some(session) = self.sessions.pop() {
                if let Ok(room_key) = serde_json::to_value(session.export().await) {
                    return Ok(Some(room_key));
                }
            }
            if let Some(room) = self.rooms.get(self.at) {
                self.sessions = self.store.get_inbound_group_sessions_by_room_id(room).await?;
                self.at += 1;
                self.missing = self.missing.saturating_sub(self.sessions.len());
            } else if self.missing > 0 {
                // The store is from before the note.
                let mut others = self.store.get_inbound_group_sessions().await?;
                others.retain(|session| {
                    self.rooms
                        .binary_search_by(|room| (**room).cmp(session.room_id()))
                        .is_err()
                });
                // Without the note it is as slow the next time.
                let _ = self.noted.note(self.store.as_ref(), &others).await;
                self.sessions = others;
                self.missing = 0;
            } else {
                return Ok(None);
            }
        }
    }
}

/// Takes `room_keys`, each as [`export_all`] writes them.
pub(crate) async fn import_all(base: &BaseClient, room_keys: Vec<Value>) -> Result<RoomKeysImported> {
    let given = room_keys.len();
    let read: Vec<ExportedRoomKey> = room_keys
        .into_iter()
        .filter_map(|room_key| serde_json::from_value(room_key).ok())
        .filter(|room_key: &ExportedRoomKey| is_its_id(&room_key.session_id, &room_key.session_key))
        .collect();
    let result = import(base, read).await?;
    let count = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    Ok(RoomKeysImported {
        taken: count(result.imported_count),
        unreadable: count(given - result.total_count),
    })
}

/// Ends this device's outbound session of every room: its next message in a
/// room starts another.
pub(crate) async fn discard_outbound(client: &Client) -> Result<()> {
    for room in client.rooms() {
        let discarded = room.discard_room_key().await;
        discarded.map_err(|e| sdk("discard the outbound room key", e))?;
    }
    Ok(())
}

/// Imports `room_keys` as from a file: those this device does not have, or
/// has only from a later message index. They count as not backed up, and get
/// no time of use for later history invites (ADR 0009). The total of the
/// result leaves out those that matrix-sdk cannot read.
pub(crate) async fn import(base: &BaseClient, room_keys: Vec<ExportedRoomKey>) -> Result<RoomKeyImportResult> {
    let machine = base.olm_machine().await;
    let machine = machine
        .as_ref()
        .ok_or_else(|| UsirError::internal("import room keys: no crypto machine"))?;
    history::importing(machine.store().import_exported_room_keys(room_keys, |_, _| {}))
        .await
        .map_err(|e| store_error("import room keys", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use matrix_sdk_base::crypto::vodozemac::megolm::{
        GroupSession, InboundGroupSession as VodozemacSession, SessionConfig,
    };
    use serde_json::json;

    /// The message keys of `contracts/testvectors/report/megolm-evidence.json`,
    /// which the server's tests share.
    #[tokio::test]
    async fn message_keys_match_the_test_vectors() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/report/megolm-evidence.json"
        );
        let vectors: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let session = &vectors["session"];
        let room_key: ExportedRoomKey = serde_json::from_value(json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "room_id": session["room_id"],
            "session_id": session["session_id"],
            "session_key": session["session_export"],
            "sender_key": "hWC4AiLRlzbKC3ZM+GNdOLZxjsMmg1M30xewNoTc5+U",
            "sender_claimed_keys": { "ed25519": session["session_id"] },
            "forwarding_curve25519_key_chain": [],
        }))
        .unwrap();
        let session = InboundGroupSession::try_from(&room_key).unwrap();
        let messages = vectors["messages"].as_array().unwrap();
        assert!(messages.len() > 2);
        for message in messages {
            let index = u32::try_from(message["index"].as_u64().unwrap()).unwrap();
            let key = message_key(&session, index).await.unwrap();
            let key = URL_SAFE_NO_PAD.encode(key.expose());
            assert_eq!(key, message["message_key"].as_str().unwrap(), "at index {index}");
        }
    }

    #[test]
    fn the_id_of_a_session_is_its_public_key() {
        let made = GroupSession::default();
        let session = VodozemacSession::new(&made.session_key(), SessionConfig::version_1());
        let key = session.export_at_first_known_index();
        assert!(is_its_id(&made.session_id(), &key));
        let padded = format!("{}=", made.session_id());
        for other in ["", &padded, &GroupSession::default().session_id()] {
            assert!(!is_its_id(other, &key), "{other}");
        }
    }

    /// A session known only from a later message on gives no key for an
    /// earlier one, rather than the key of another message.
    #[tokio::test]
    async fn earlier_messages_have_no_key() {
        let session = {
            let mut outbound = GroupSession::default();
            for _ in 0..3 {
                outbound.encrypt("message");
            }
            let session = VodozemacSession::new(&outbound.session_key(), SessionConfig::version_1());
            let room_key: ExportedRoomKey = serde_json::from_value(json!({
                "algorithm": "m.megolm.v1.aes-sha2",
                "room_id": "!room:example.org",
                "session_id": outbound.session_id(),
                "session_key": session.export_at_first_known_index(),
                "sender_key": "hWC4AiLRlzbKC3ZM+GNdOLZxjsMmg1M30xewNoTc5+U",
                "sender_claimed_keys": { "ed25519": outbound.session_id() },
                "forwarding_curve25519_key_chain": [],
            }))
            .unwrap();
            InboundGroupSession::try_from(&room_key).unwrap()
        };
        assert_eq!(session.first_known_index(), 3);
        assert!(message_key(&session, 3).await.is_ok());
        let refused = message_key(&session, 2).await.unwrap_err();
        assert_eq!(refused.code, codes::ROOM_KEY_INDEX_UNAVAILABLE);
    }
}
