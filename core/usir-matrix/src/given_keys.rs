// SPDX-License-Identifier: AGPL-3.0-only

//! Whom this device's room keys in the channels of communities were for, to
//! give them to the next phone of the same people
//! (`docs/adr/0041-room-keys-that-a-phone-asks-for.md`).
//!
//! Whoever writes gives the room key to the devices that the others have at
//! that moment. Nobody can open any more what waits on the server for a phone
//! that got lost, and the next phone of its account gets the room keys only of
//! what is written after the others have heard of it and after the account has
//! vouched for it. So it asks for those in between ([`crate::missing_keys`]),
//! and here the device that made them looks up whether it may have them.
//!
//! A room key goes only to an account that was to get it when it was in use
//! ([`KeyRules::readers`](crate::key_rules::KeyRules::readers)), whether it
//! had a device to send it to or not, with the identity that the account had
//! then, and from the message on that was the next one then. So a server that
//! makes up a device gets nothing, and neither does whoever logs in without
//! the recovery secret and sets up a new identity. An account whose identity
//! this device did not know is not in the record.
//!
//! Each record is a value in the SDK's crypto store, which encrypts it and has
//! the same room keys anyway. The accounts in it are digests: in a community
//! of thousands they take 16 bytes each instead of a hundred.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::{OwnedRoomId, RoomId, UserId};
use matrix_sdk_base::crypto::olm::{OutboundGroupSession, PickledOutboundGroupSession};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use usir_types::{MasterKey, Timestamp};

use crate::key_rules::{ChannelKey, master_key_of};

/// The message that gives a room key to a device.
pub(crate) const ROOM_KEY: &str = "m.room_key";

/// The custom value of the crypto store that lists the records.
const LIST: &str = "org.usir.given_keys";

/// How long a record is kept. Whoever has no phone for longer misses what was
/// said meanwhile.
pub(crate) const KEEPS: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How many records there are at most.
const MOST: usize = 200;

/// How many accounts all of them have at most: 16 bytes for each.
const MOST_ACCOUNTS: usize = 250_000;

/// An account with its identity.
type Account = [u8; 16];

/// The records. The lock is for changing them. It has for each channel the
/// room key that was noted last since the app was opened, and the list
/// ([`ChannelKey::list`]) that it was for.
#[derive(Debug, Default)]
pub(crate) struct GivenKeys(AsyncMutex<HashMap<OwnedRoomId, (String, Option<u64>)>>);

/// One of the records, in the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    room: OwnedRoomId,
    session: String,
    /// When an account was added for the last time.
    at: Timestamp,
    /// How many accounts there are.
    accounts: usize,
}

/// Whom a room key was for.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Record {
    /// Whether it may go to people who are invited later (MSC3061).
    shared_history: bool,
    parts: Vec<Part>,
}

/// Those whom it was for from the same message on.
#[derive(Debug, Serialize, Deserialize)]
struct Part {
    /// The room key as it was then. It opens nothing from before.
    key: String,
    #[serde(with = "accounts")]
    accounts: BTreeSet<Account>,
}

impl GivenKeys {
    /// Whether everybody is noted whom `key` is for now.
    pub(crate) async fn knows_all(&self, key: &ChannelKey) -> bool {
        let noted = self.0.lock().await;
        let noted = noted.get(key.session.room_id());
        noted.is_some_and(|(session, list)| session == key.session.session_id() && *list == key.list)
    }

    /// Notes at `now` that `key` is for its users. To be called before it is
    /// stored: the app may end in between, and a record of one that nobody
    /// got does no harm.
    pub(crate) async fn note(
        &self,
        store: &DynCryptoStore,
        key: &ChannelKey,
        now: Timestamp,
    ) -> Result<(), CryptoStoreError> {
        let ChannelKey {
            session,
            pickle,
            users,
            list,
        } = key;
        let mut accounts = BTreeSet::new();
        for user in users {
            let identity = store.get_user_identity(user).await?;
            if let Some(master_key) = identity.as_ref().and_then(master_key_of) {
                accounts.insert(account(user, &master_key));
            }
        }
        let mut noted = self.0.lock().await;
        if !accounts.is_empty() {
            add(store, session, pickle, accounts, now).await?;
        }
        let as_noted = (session.session_id().to_owned(), *list);
        noted.insert(session.room_id().to_owned(), as_noted);
        Ok(())
    }
}

/// Adds `accounts` to the record of `session`, from the next message on.
async fn add(
    store: &DynCryptoStore,
    session: &OutboundGroupSession,
    pickle: &PickledOutboundGroupSession,
    mut accounts: BTreeSet<Account>,
    now: Timestamp,
) -> Result<(), CryptoStoreError> {
    let name = name(session.room_id(), session.session_id());
    let mut record = load(store, &name).await?.unwrap_or_default();
    // What they have begins earlier.
    accounts.retain(|account| !record.parts.iter().any(|part| part.accounts.contains(account)));
    if accounts.is_empty() {
        return Ok(());
    }
    let key = session.session_key().await.to_base64();
    record.shared_history = matches!(
        pickle.settings.history_visibility,
        HistoryVisibility::Shared | HistoryVisibility::WorldReadable
    );
    match record.parts.iter_mut().find(|part| part.key == key) {
        Some(part) => part.accounts.extend(accounts),
        None => record.parts.push(Part { key, accounts }),
    }
    // First the list: what is not in there stays for good.
    let entry = Entry {
        room: session.room_id().to_owned(),
        session: session.session_id().to_owned(),
        at: now,
        accounts: record.parts.iter().map(|part| part.accounts.len()).sum(),
    };
    list(store, entry).await?;
    store.set_custom_value(&name, serde_json::to_vec(&record)?).await
}

/// The content of the `m.room_key` that gives `user` the room key `session` of
/// `room` from the message on that it was for that account; `None` when it
/// never was, or when the account had another identity than the one with
/// `master_key`.
pub(crate) async fn once_more(
    store: &DynCryptoStore,
    room: &RoomId,
    session: &str,
    user: &UserId,
    master_key: &MasterKey,
) -> Result<Option<Value>, CryptoStoreError> {
    let Some(record) = load(store, &name(room, session)).await? else {
        return Ok(None);
    };
    let account = account(user, master_key);
    let part = record.parts.iter().find(|part| part.accounts.contains(&account));
    Ok(part.map(|part| {
        json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "room_id": room,
            "session_id": session,
            "session_key": part.key,
            "shared_history": record.shared_history,
        })
    }))
}

fn name(room: &RoomId, session: &str) -> String {
    format!("org.usir.given_key|{room}|{session}")
}

fn account(user: &UserId, master_key: &MasterKey) -> Account {
    // No user ID has a line break.
    let digest = Sha256::digest(format!("{user}\n{}", master_key.as_str()));
    let mut account = [0; 16];
    account.copy_from_slice(&digest[..16]);
    account
}

/// The record with this name; `None` also when nobody can read it.
async fn load(store: &DynCryptoStore, name: &str) -> Result<Option<Record>, CryptoStoreError> {
    let bytes = store.get_custom_value(name).await?;
    Ok(bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok()))
}

/// Puts `entry` at the end of the list, and takes the records away that are too
/// old or too many.
async fn list(store: &DynCryptoStore, entry: Entry) -> Result<(), CryptoStoreError> {
    let bytes = store.get_custom_value(LIST).await?;
    let entries: Option<Vec<Entry>> = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let mut entries = entries.unwrap_or_default();
    entries.retain(|other| (&other.room, &other.session) != (&entry.room, &entry.session));
    let oldest = entry.at.saturating_sub(KEEPS);
    entries.push(entry);
    let mut kept = Vec::new();
    let mut accounts = 0;
    // The newest first, which stays in any case.
    for entry in entries.into_iter().rev() {
        accounts += entry.accounts;
        if kept.is_empty() || (kept.len() < MOST && accounts <= MOST_ACCOUNTS && entry.at >= oldest) {
            kept.push(entry);
        } else {
            store.remove_custom_value(&name(&entry.room, &entry.session)).await?;
        }
    }
    kept.reverse();
    store.set_custom_value(LIST, serde_json::to_vec(&kept)?).await
}

/// The accounts of a [`Part`] as one text, which is a third of the size of a
/// list.
mod accounts {
    use std::collections::BTreeSet;

    use matrix_sdk_base::crypto::vodozemac::{base64_decode, base64_encode};
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};

    use super::Account;

    pub(super) fn serialize<S: Serializer>(accounts: &BTreeSet<Account>, to: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = accounts.iter().flatten().copied().collect();
        to.serialize_str(&base64_encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<BTreeSet<Account>, D::Error> {
        let text = String::deserialize(from)?;
        let bytes = base64_decode(text).map_err(D::Error::custom)?;
        let (accounts, rest) = bytes.as_chunks();
        match rest {
            [] => Ok(accounts.iter().copied().collect()),
            _ => Err(D::Error::custom("not a whole number of accounts")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk::ruma::events::AnyMessageLikeEventContent;
    use matrix_sdk::ruma::{device_id, room_id, user_id};
    use matrix_sdk_base::crypto::olm::Account as Device;
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::crypto::vodozemac::megolm::{InboundGroupSession, SessionConfig, SessionKey};
    use matrix_sdk_base::crypto::{EncryptionSettings, OlmMachineBuilder};
    use usir_testkit::block_on;

    use super::*;
    use crate::key_rules::tests::{published, raw, show};

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn room() -> &'static RoomId {
        room_id!("!room:s")
    }

    fn at(time: Duration) -> Timestamp {
        Timestamp::from_millis(0).saturating_add(time)
    }

    /// The store of a phone that knows the identities of `users`, and their
    /// master keys.
    async fn store_that_knows(users: &[&UserId]) -> (Arc<DynCryptoStore>, Vec<MasterKey>) {
        let store = MemoryStore::new().into_crypto_store();
        let phone = OlmMachineBuilder::new(user_id!("@alice:s"), device_id!("ALICE"))
            .with_crypto_store(Arc::clone(&store))
            .build()
            .await
            .unwrap();
        let mut master_keys = Vec::new();
        for user in users {
            let theirs = published(user, device_id!("THEIRS")).await;
            show(&phone, user, &theirs, &[&theirs]).await;
            master_keys.push(MasterKey::new(theirs.master_key));
        }
        (store, master_keys)
    }

    fn session() -> OutboundGroupSession {
        let device = Device::with_device_id(user_id!("@alice:s"), device_id!("ALICE"));
        let keys = Arc::new(device.identity_keys());
        OutboundGroupSession::new(device_id!("ALICE").into(), keys, room(), EncryptionSettings::default()).unwrap()
    }

    async fn for_users(session: &OutboundGroupSession, users: &[&UserId]) -> ChannelKey {
        ChannelKey {
            session: session.clone(),
            pickle: session.pickle().await,
            users: users.iter().map(|user| (*user).to_owned()).collect(),
            list: None,
        }
    }

    /// The first message of `session` that whoever gets `key` can read.
    fn opens_from(key: Option<Value>, session: &OutboundGroupSession) -> Option<u32> {
        let key = key?;
        assert_eq!(key["algorithm"], "m.megolm.v1.aes-sha2");
        assert_eq!(
            (key["room_id"].as_str(), key["shared_history"].as_bool()),
            (Some("!room:s"), Some(true))
        );
        assert_eq!(key["session_id"], session.session_id());
        let key = SessionKey::from_base64(key["session_key"].as_str()?).unwrap();
        let opens = InboundGroupSession::new(&key, SessionConfig::version_1());
        assert_eq!(opens.session_id(), session.session_id());
        Some(opens.first_known_index())
    }

    #[test]
    fn whomever_a_key_was_for_gets_it_from_the_same_message_on() {
        block_on(async {
            let (bob, carol, dave) = (user_id!("@bob:s"), user_id!("@carol:s"), user_id!("@dave:s"));
            let (store, master_keys) = store_that_knows(&[bob, carol, dave]).await;
            let session = session();
            let given = GivenKeys::default();
            let for_bob = for_users(&session, &[bob]).await;
            given.note(&*store, &for_bob, at(DAY)).await.unwrap();
            let hi = raw::<AnyMessageLikeEventContent>(&json!({ "body": "Hi" }));
            session.encrypt("m.room.message", &hi).await;
            // Bob has another phone by then, and the messages to it wait as
            // well.
            let later = for_users(&session, &[bob, carol]).await;
            given.note(&*store, &later, at(DAY)).await.unwrap();
            given.note(&*store, &later, at(DAY)).await.unwrap();

            let once_more = async |room: &RoomId, session: &OutboundGroupSession, user, master_key| {
                let key = once_more(&*store, room, session.session_id(), user, master_key).await;
                opens_from(key.unwrap(), session)
            };
            assert_eq!(once_more(room(), &session, bob, &master_keys[0]).await, Some(0));
            assert_eq!(once_more(room(), &session, carol, &master_keys[1]).await, Some(1));
            assert_eq!(
                once_more(room(), &session, dave, &master_keys[2]).await,
                None,
                "it was never for dave"
            );
            assert_eq!(
                once_more(room(), &session, bob, &master_keys[1]).await,
                None,
                "another identity"
            );
            assert_eq!(
                once_more(room_id!("!other:s"), &session, bob, &master_keys[0]).await,
                None
            );
            assert_eq!(
                once_more(room(), &super::tests::session(), bob, &master_keys[0]).await,
                None
            );
        });
    }

    #[test]
    fn it_is_known_for_whom_the_key_in_use_has_been_noted() {
        block_on(async {
            let bob = user_id!("@bob:s");
            let (store, _) = store_that_knows(&[bob]).await;
            let given = GivenKeys::default();
            let now = ChannelKey {
                list: Some(1),
                ..for_users(&session(), &[bob]).await
            };
            assert!(!given.knows_all(&now).await);
            given.note(&*store, &now, at(DAY)).await.unwrap();
            assert!(given.knows_all(&now).await);

            let others = ChannelKey { list: Some(2), ..now };
            assert!(!given.knows_all(&others).await, "somebody came or went");
            // Also when nobody can be noted.
            let next = for_users(&session(), &[]).await;
            assert!(!given.knows_all(&next).await);
            given.note(&*store, &next, at(DAY)).await.unwrap();
            assert!(given.knows_all(&next).await && !given.knows_all(&others).await);
        });
    }

    #[test]
    fn records_are_kept_for_a_month_and_only_so_many() {
        block_on(async {
            let bob = user_id!("@bob:s");
            let (store, master_keys) = store_that_knows(&[bob]).await;
            let given = GivenKeys::default();
            let mut sessions = Vec::new();
            for _ in 0..MOST + 2 {
                sessions.push(session());
                let key = for_users(sessions.last().unwrap(), &[bob]).await;
                given.note(&*store, &key, at(DAY)).await.unwrap();
            }
            let are_there = async || {
                let mut are_there = Vec::new();
                for session in &sessions {
                    let key = once_more(&*store, room(), session.session_id(), bob, &master_keys[0]).await;
                    are_there.push(key.unwrap().is_some());
                }
                are_there
            };
            let expected: Vec<bool> = (0..MOST + 2).map(|at| at >= 2).collect();
            assert_eq!(are_there().await, expected);

            let last = for_users(&session(), &[bob]).await;
            given.note(&*store, &last, at(DAY + KEEPS)).await.unwrap();
            assert_eq!(are_there().await.iter().filter(|is_there| **is_there).count(), MOST - 1);
            let last = for_users(&session(), &[bob]).await;
            let later = at(DAY + KEEPS + Duration::from_millis(1));
            given.note(&*store, &last, later).await.unwrap();
            assert!(are_there().await.iter().all(|is_there| !is_there));
        });
    }

    #[test]
    fn a_record_that_nobody_can_read_counts_as_none() {
        block_on(async {
            let bob = user_id!("@bob:s");
            let (store, master_keys) = store_that_knows(&[bob]).await;
            let session = session();
            let name = name(room(), session.session_id());
            for broken in [
                &b"?"[..],
                br#"{"shared_history":true,"parts":[{"key":"","accounts":"AAAA"}]}"#,
            ] {
                store.set_custom_value(&name, broken.to_vec()).await.unwrap();
                store.set_custom_value(LIST, broken.to_vec()).await.unwrap();
                let key = async || {
                    once_more(&*store, room(), session.session_id(), bob, &master_keys[0])
                        .await
                        .unwrap()
                };
                assert_eq!(key().await, None);
                let for_bob = for_users(&session, &[bob]).await;
                GivenKeys::default().note(&*store, &for_bob, at(DAY)).await.unwrap();
                assert_eq!(opens_from(key().await, &session), Some(0));
            }
        });
    }
}
