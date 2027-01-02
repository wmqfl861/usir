// SPDX-License-Identifier: AGPL-3.0-only

//! The room keys that this device lacks in the channels of communities, and
//! those that others ask it for
//! (`docs/adr/0041-room-keys-that-a-phone-asks-for.md`).
//!
//! A phone that comes in the place of one that got lost cannot read what was
//! written in between: the room keys went to the other one, or to none. So it
//! asks the phones of those who wrote that ([`REQUEST`]), and they give it
//! these room keys if they were for its account ([`crate::given_keys`]).
//!
//! What is missing is a value in the SDK's crypto store, which encrypts it. It
//! has the keys that this device has asked for as well, until it would not ask
//! for them any more: whoever scrolls through the messages sees them again and
//! again.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk::deserialized_responses::{TimelineEvent, TimelineEventKind, UnableToDecryptReason};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_types::matrix::ToDeviceEvent;
use usir_types::{DeviceId, Timestamp};

use crate::client::megolm_position;
use crate::given_keys::KEEPS;
use crate::senders::Timeline;

/// The message that asks for room keys (C4).
pub(crate) const REQUEST: &str = "org.usir.community.key_request";

/// The custom value of the crypto store that has what is missing.
const LIST: &str = "org.usir.missing_keys";

/// How long a room key may take. One from another server can come later than the
/// message, and a new phone first gets those in the key backup.
pub(crate) const MAY_TAKE: Duration = Duration::from_secs(2 * 60);

/// After how long to ask once more, and then for the last time. The first
/// message waits on the server until the other phone is there, so this is for
/// the case that it, or the answer, got lost.
const AGAIN_AFTER: [Duration; 2] = [Duration::from_secs(24 * 60 * 60), Duration::from_secs(5 * 24 * 60 * 60)];

/// How many keys are in the list at most.
const MOST: usize = 500;

/// How many of them one message asks for at most.
const MOST_AT_ONCE: usize = 50;

/// How many messages that ask this device for some wait at most, how many of
/// them from one account, and how many keys that gets until the app ends.
const MOST_WAITING: usize = 200;
const MOST_WAITING_OF_ONE: usize = 50;
const MOST_GIVEN: usize = 500;

/// How often this device tries to answer one of them.
const TRIES: u8 = 3;

/// A room key that this device lacks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Missing {
    room: OwnedRoomId,
    session: String,
    /// Whoever wrote with it.
    sender: OwnedUserId,
    /// The first message that this device cannot read, as its place in the
    /// session.
    index: u32,
    /// When the last one was written, as the servers say.
    written_at: Timestamp,
    /// When to ask for it, and how often that was done.
    next: Timestamp,
    asked: usize,
}

impl Missing {
    /// The room key that `event` in `room` needs, if this device lacks it.
    fn of(room: &RoomId, event: &TimelineEvent, now: Timestamp) -> Option<Self> {
        let TimelineEventKind::UnableToDecrypt { event, utd_info } = &event.kind else {
            return None;
        };
        match utd_info.reason {
            // Also when the other phone told this one that it gives it none:
            // that was before the account had vouched for this phone.
            UnableToDecryptReason::MissingMegolmSession { .. } => {}
            UnableToDecryptReason::UnknownMegolmMessageIndex => {}
            _ => return None,
        }
        let event: Value = event.deserialize_as_unchecked().ok()?;
        let (session, index) = megolm_position(&event).ok()?;
        Some(Self {
            room: room.to_owned(),
            session,
            sender: event["sender"].as_str()?.try_into().ok()?,
            index,
            written_at: Timestamp::said_by_server(event["origin_server_ts"].as_i64()?),
            next: now.saturating_add(MAY_TAKE),
            asked: 0,
        })
    }

    /// Whether whoever wrote that may still know who got the key.
    fn is_recent(&self, now: Timestamp) -> bool {
        self.written_at >= now.saturating_sub(KEEPS)
    }

    fn is_same(&self, other: &Self) -> bool {
        (&self.room, &self.session, &self.sender) == (&other.room, &other.session, &other.sender)
    }
}

/// What to ask somebody for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    pub(crate) room: OwnedRoomId,
    pub(crate) sender: OwnedUserId,
    pub(crate) sessions: Vec<String>,
    /// When the last of the messages was written.
    pub(crate) written_at: Timestamp,
}

impl Ask {
    /// The content of the [`REQUEST`].
    pub(crate) fn content(&self) -> Value {
        json!({ "v": 1, "room_id": self.room, "session_ids": self.sessions })
    }

    /// Whether it is about `missing`.
    fn has(&self, missing: &Missing) -> bool {
        (&self.room, &self.sender) == (&missing.room, &missing.sender) && self.sessions.contains(&missing.session)
    }
}

/// The room keys that this device lacks. The lock is for changing them.
#[derive(Debug, Default)]
pub(crate) struct MissingKeys(AsyncMutex<()>);

impl MissingKeys {
    /// Notes what these messages need that this device lacks.
    pub(crate) async fn note(
        &self,
        store: &DynCryptoStore,
        timelines: &[Timeline<'_>],
        now: Timestamp,
    ) -> Result<(), CryptoStoreError> {
        let mut missing = Vec::new();
        for (room, events) in timelines {
            missing.extend(events.iter().filter_map(|event| Missing::of(room, event, now)));
        }
        missing.retain(|missing| missing.is_recent(now));
        if missing.is_empty() {
            return Ok(());
        }
        let _one_at_a_time = self.0.lock().await;
        let before = load(store).await?;
        let mut all = before.clone();
        for missing in missing {
            match all.iter_mut().find(|known| known.is_same(&missing)) {
                Some(known) => {
                    known.index = known.index.min(missing.index);
                    known.written_at = known.written_at.max(missing.written_at);
                }
                None => all.push(missing),
            }
        }
        all.retain(|missing| missing.is_recent(now));
        let too_many = all.len().saturating_sub(MOST);
        all.drain(..too_many);
        if all == before {
            return Ok(());
        }
        save(store, &all).await
    }

    /// What to ask for at `now`, by whom it is and where. A key that has come
    /// meanwhile is not missing any more.
    pub(crate) async fn due(&self, store: &DynCryptoStore, now: Timestamp) -> Result<Vec<Ask>, CryptoStoreError> {
        let _one_at_a_time = self.0.lock().await;
        let mut all = load(store).await?;
        let mut asks: Vec<Ask> = Vec::new();
        let mut come = Vec::new();
        for missing in all.iter().filter(|missing| missing.next <= now) {
            let session = store.get_inbound_group_session(&missing.room, &missing.session).await?;
            if session.is_some_and(|session| session.first_known_index() <= missing.index) {
                come.push(missing.clone());
                continue;
            }
            let same = asks.iter_mut().find(|ask| {
                (&ask.room, &ask.sender) == (&missing.room, &missing.sender) && ask.sessions.len() < MOST_AT_ONCE
            });
            match same {
                Some(ask) => {
                    ask.sessions.push(missing.session.clone());
                    ask.written_at = ask.written_at.max(missing.written_at);
                }
                None => asks.push(Ask {
                    room: missing.room.clone(),
                    sender: missing.sender.clone(),
                    sessions: vec![missing.session.clone()],
                    written_at: missing.written_at,
                }),
            }
        }
        if !come.is_empty() {
            all.retain(|missing| !come.contains(missing));
            save(store, &all).await?;
        }
        Ok(asks)
    }

    /// Notes that this device has asked for what is in `ask`, or that there is
    /// nobody to ask: it tries again later.
    pub(crate) async fn note_asked(
        &self,
        store: &DynCryptoStore,
        ask: &Ask,
        now: Timestamp,
    ) -> Result<(), CryptoStoreError> {
        let _one_at_a_time = self.0.lock().await;
        let mut all = load(store).await?;
        for missing in all.iter_mut().filter(|missing| ask.has(missing)) {
            let again = AGAIN_AFTER.get(missing.asked);
            missing.next = again.map_or(Timestamp::LAST_DATE, |after| now.saturating_add(*after));
            missing.asked += 1;
        }
        save(store, &all).await
    }

    /// Nobody is to be asked for what is in `ask`.
    pub(crate) async fn forget(&self, store: &DynCryptoStore, ask: &Ask) -> Result<(), CryptoStoreError> {
        let _one_at_a_time = self.0.lock().await;
        let mut all = load(store).await?;
        all.retain(|missing| !ask.has(missing));
        save(store, &all).await
    }
}

/// What is missing, the oldest first; nothing when nobody can read that.
async fn load(store: &DynCryptoStore) -> Result<Vec<Missing>, CryptoStoreError> {
    let bytes = store.get_custom_value(LIST).await?;
    let missing = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Ok(missing.unwrap_or_default())
}

async fn save(store: &DynCryptoStore, missing: &[Missing]) -> Result<(), CryptoStoreError> {
    store.set_custom_value(LIST, serde_json::to_vec(missing)?).await
}

/// A message that asks this device for room keys.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Request {
    pub(crate) user: OwnedUserId,
    /// The device that asks, and the only one that gets an answer.
    pub(crate) device: DeviceId,
    pub(crate) room: OwnedRoomId,
    pub(crate) sessions: Vec<String>,
}

impl Request {
    /// The request that `message` is; `None` when it does not follow the format.
    fn of(message: &ToDeviceEvent) -> Option<Self> {
        let sessions = message.content["session_ids"].as_array()?.iter();
        Some(Self {
            user: message.sender.as_str().try_into().ok()?,
            device: message.sender_device.clone()?,
            room: message.content["room_id"].as_str()?.try_into().ok()?,
            sessions: sessions
                .take(MOST_AT_ONCE)
                .filter_map(|session| session.as_str().map(ToOwned::to_owned))
                .collect(),
        })
    }
}

/// What others ask this device for. Only while the app runs: they ask again.
#[derive(Debug, Default)]
pub(crate) struct Requests(Mutex<Waiting>);

#[derive(Debug, Default)]
struct Waiting {
    /// The next one first, with how often this device has tried.
    requests: VecDeque<(Request, u8)>,
    /// The devices of each account, and what they got.
    given: HashMap<OwnedUserId, HashSet<(DeviceId, String)>>,
}

impl Requests {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has `message` wait for an answer if it asks for keys.
    pub(crate) fn add(&self, message: &ToDeviceEvent) {
        let Some(request) = Request::of(message) else {
            return;
        };
        let mut waiting = self.lock();
        let of_this_one = waiting.requests.iter().filter(|(other, _)| other.user == request.user);
        if of_this_one.count() < MOST_WAITING_OF_ONE && waiting.requests.len() < MOST_WAITING {
            waiting.requests.push_back((request, 0));
        }
    }

    /// The one to answer next.
    pub(crate) fn next(&self) -> Option<Request> {
        self.lock().requests.front().map(|(request, _)| request.clone())
    }

    /// The first one is answered, or is not to be.
    pub(crate) fn done(&self) {
        self.lock().requests.pop_front();
    }

    /// The first one could not be answered: it waits behind the others, unless
    /// that was so a few times already.
    pub(crate) fn failed(&self) {
        let mut waiting = self.lock();
        if let Some((request, tries)) = waiting.requests.pop_front().filter(|(_, tries)| tries + 1 < TRIES) {
            waiting.requests.push_back((request, tries + 1));
        }
    }

    /// Whether the device that sent `request` may still get `session`, and has
    /// not got it since the app was opened.
    pub(crate) fn may_give(&self, request: &Request, session: &str) -> bool {
        self.lock().given.get(&request.user).is_none_or(|given| {
            given.len() < MOST_GIVEN && !given.contains(&(request.device.clone(), session.to_owned()))
        })
    }

    /// It has got it.
    pub(crate) fn note_given(&self, request: &Request, session: &str) {
        let given = (request.device.clone(), session.to_owned());
        self.lock().given.entry(request.user.clone()).or_default().insert(given);
    }
}

/// When an account came into a room, by its `member` event there. Another name
/// or picture makes a new one as well, so it only tells if it says what was
/// before.
pub(crate) fn came_in(member: &Value) -> Option<Timestamp> {
    let before = member["unsigned"]["prev_content"]["membership"].as_str()?;
    let is_join = member["content"]["membership"] == "join" && before != "join";
    let at = member["origin_server_ts"].as_i64()?;
    is_join.then(|| Timestamp::said_by_server(at))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk::deserialized_responses::{UnableToDecryptInfo, WithheldCode};
    use matrix_sdk::ruma::{owned_room_id, owned_user_id, room_id};
    use matrix_sdk_base::crypto::olm::{InboundGroupSession, SenderData};
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::crypto::types::EventEncryptionAlgorithm;
    use matrix_sdk_base::crypto::vodozemac::megolm::{GroupSession, SessionConfig, SessionKey};
    use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, Ed25519SecretKey};
    use usir_testkit::block_on;
    use usir_types::UserId;

    use super::*;
    use crate::key_rules::tests::raw;

    const MINUTE: Duration = Duration::from_secs(60);
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn room() -> &'static RoomId {
        room_id!("!room:s")
    }

    fn at(time: Duration) -> Timestamp {
        Timestamp::from_millis(0).saturating_add(time)
    }

    /// What somebody writes with one room key.
    struct Writer {
        name: &'static str,
        session: GroupSession,
    }

    impl Writer {
        fn new(name: &'static str) -> Self {
            let session = GroupSession::new(SessionConfig::version_1());
            Self { name, session }
        }

        /// The next message, as somebody sees it who cannot read it.
        fn writes(&mut self, time: Timestamp, reason: UnableToDecryptReason) -> TimelineEvent {
            let event = json!({
                "type": "m.room.encrypted",
                "sender": self.name,
                "event_id": "$event",
                "origin_server_ts": time.as_millis(),
                "content": {
                    "algorithm": "m.megolm.v1.aes-sha2",
                    "session_id": self.session.session_id(),
                    "ciphertext": self.session.encrypt("Hi").to_base64(),
                },
            });
            let session_id = Some(self.session.session_id());
            TimelineEvent::from_utd(raw(&event), UnableToDecryptInfo { session_id, reason })
        }

        fn writes_at(&mut self, time: Timestamp) -> TimelineEvent {
            self.writes(
                time,
                UnableToDecryptReason::MissingMegolmSession { withheld_code: None },
            )
        }
    }

    fn session_from(key: &SessionKey) -> InboundGroupSession {
        InboundGroupSession::new(
            Curve25519PublicKey::from_bytes([7; 32]),
            Ed25519SecretKey::new().public_key(),
            room(),
            key,
            SenderData::unknown(),
            None,
            EventEncryptionAlgorithm::MegolmV1AesSha2,
            None,
            true,
        )
        .unwrap()
    }

    /// The list of a phone.
    struct List {
        store: Arc<DynCryptoStore>,
        keys: MissingKeys,
    }

    impl List {
        fn new() -> Self {
            Self {
                store: MemoryStore::new().into_crypto_store(),
                keys: MissingKeys::default(),
            }
        }

        async fn notes(&self, events: &[TimelineEvent], now: Timestamp) {
            let timelines = [(room(), events)];
            self.keys.note(&*self.store, &timelines, now).await.unwrap();
        }

        /// Whom to ask at `now`, and for how many keys.
        async fn asks(&self, now: Timestamp) -> Vec<(OwnedUserId, usize)> {
            let due = self.keys.due(&*self.store, now).await.unwrap();
            due.iter().map(|ask| (ask.sender.clone(), ask.sessions.len())).collect()
        }

        async fn has_asked(&self, now: Timestamp) {
            for ask in self.keys.due(&*self.store, now).await.unwrap() {
                self.keys.note_asked(&*self.store, &ask, now).await.unwrap();
            }
        }
    }

    #[test]
    fn a_phone_asks_three_times_and_not_at_once() {
        block_on(async {
            let list = List::new();
            let (mut bob, mut again, mut carol) =
                (Writer::new("@bob:s"), Writer::new("@bob:s"), Writer::new("@carol:s"));
            let now = at(40 * DAY);
            let gives_none = UnableToDecryptReason::MissingMegolmSession {
                withheld_code: Some(WithheldCode::Unverified),
            };
            let bobs = [bob.writes_at(now), bob.writes_at(now), again.writes(now, gives_none)];
            list.notes(&bobs, now).await;
            list.notes(&[carol.writes_at(now)], now.saturating_add(MINUTE)).await;
            assert_eq!(list.asks(now.saturating_add(MINUTE)).await, []);
            let due = now.saturating_add(MAY_TAKE);
            let (to_bob, to_carol) = ((owned_user_id!("@bob:s"), 2), (owned_user_id!("@carol:s"), 1));
            assert_eq!(list.asks(due).await, std::slice::from_ref(&to_bob));
            let content = list.keys.due(&*list.store, due).await.unwrap()[0].content();
            let sessions = [bob.session.session_id(), again.session.session_id()];
            assert_eq!(
                content,
                json!({ "v": 1, "room_id": "!room:s", "session_ids": sessions })
            );

            let mut now = due.saturating_add(MINUTE);
            for after in AGAIN_AFTER {
                assert_eq!(list.asks(now).await, [to_bob.clone(), to_carol.clone()]);
                list.has_asked(now).await;
                // Whoever scrolls sees it again.
                list.notes(&bobs, now).await;
                now = now.saturating_add(after);
                assert_eq!(list.asks(now.saturating_sub(MINUTE)).await, []);
            }
            assert_eq!(list.asks(now).await, [to_bob, to_carol]);
            list.has_asked(now).await;
            assert_eq!(list.asks(now.saturating_add(300 * DAY)).await, []);
        });
    }

    #[test]
    fn a_key_that_has_come_or_is_too_old_is_not_missing() {
        block_on(async {
            let list = List::new();
            let now = at(40 * DAY);
            let old = Writer::new("@bob:s").writes_at(now.saturating_sub(KEEPS + MINUTE));
            let broken = Writer::new("@bob:s").writes(now, UnableToDecryptReason::MegolmDecryptionFailure);
            list.notes(&[old, broken], now).await;
            let due = now.saturating_add(MAY_TAKE);
            assert_eq!(list.asks(due).await, []);

            let mut bob = Writer::new("@bob:s");
            let (from_first, first) = (bob.session.session_key(), bob.writes_at(now));
            let from_second = bob.session.session_key();
            let second = bob.writes(now, UnableToDecryptReason::UnknownMegolmMessageIndex);
            list.notes(&[second, first], now).await;
            let asks = [(owned_user_id!("@bob:s"), 1)];
            assert_eq!(list.asks(due).await, asks);
            let save = async |key| {
                let sessions = vec![session_from(key)];
                list.store.save_inbound_group_sessions(sessions, None).await.unwrap();
            };
            save(&from_second).await;
            assert_eq!(list.asks(due).await, asks, "it does not open the first one");
            save(&from_first).await;
            assert_eq!(list.asks(due).await, []);
            assert!(load(&*list.store).await.unwrap().is_empty());
        });
    }

    #[test]
    fn the_list_has_an_end() {
        block_on(async {
            let list = List::new();
            let now = at(40 * DAY);
            let events: Vec<_> = (0..MOST + 1).map(|_| Writer::new("@bob:s").writes_at(now)).collect();
            list.notes(&events, now).await;
            let asks = list.keys.due(&*list.store, now.saturating_add(MAY_TAKE)).await.unwrap();
            assert_eq!(asks.len(), MOST.div_ceil(MOST_AT_ONCE));
            assert!(asks.iter().all(|ask| ask.sessions.len() == MOST_AT_ONCE));
            list.keys.forget(&*list.store, &asks[0]).await.unwrap();
            assert_eq!(load(&*list.store).await.unwrap().len(), MOST - MOST_AT_ONCE);

            // A month later none of it counts any more.
            let later = now.saturating_add(KEEPS + MINUTE);
            list.notes(&[Writer::new("@bob:s").writes_at(later)], later).await;
            assert_eq!(load(&*list.store).await.unwrap().len(), 1);
            list.store.set_custom_value(LIST, b"?".to_vec()).await.unwrap();
            assert_eq!(list.asks(later).await, []);
        });
    }

    fn message(content: Value) -> ToDeviceEvent {
        ToDeviceEvent {
            sender: UserId::new("@bob:s"),
            sender_device: Some(DeviceId::new("BOB")),
            sender_key: None,
            sender_master_key: None,
            event_type: REQUEST.to_owned(),
            content,
        }
    }

    #[test]
    fn requests_are_answered_one_after_another() {
        let requests = Requests::default();
        for wrong in [
            json!({}),
            json!({ "room_id": "?", "session_ids": [] }),
            json!({ "room_id": "!room:s" }),
        ] {
            requests.add(&message(wrong));
        }
        requests.add(&ToDeviceEvent {
            sender_device: None,
            ..message(json!({ "room_id": "!room:s", "session_ids": ["one"] }))
        });
        assert_eq!(requests.next(), None);

        let many: Vec<String> = (0..=MOST_AT_ONCE).map(|at| at.to_string()).collect();
        requests.add(&message(
            json!({ "room_id": "!room:s", "session_ids": ["one", 2, "two"] }),
        ));
        requests.add(&message(json!({ "room_id": "!other:s", "session_ids": many })));
        let first = requests.next().unwrap();
        let expected = Request {
            user: owned_user_id!("@bob:s"),
            device: DeviceId::new("BOB"),
            room: owned_room_id!("!room:s"),
            sessions: vec!["one".to_owned(), "two".to_owned()],
        };
        assert_eq!(first, expected);
        requests.failed();
        let second = requests.next().unwrap();
        assert_eq!(
            (second.room.as_str(), second.sessions.len()),
            ("!other:s", MOST_AT_ONCE)
        );
        requests.done();
        for _ in 1..TRIES {
            assert_eq!(requests.next().as_ref(), Some(&first));
            requests.failed();
        }
        assert_eq!(requests.next(), None);

        let ask = |user: &str| {
            requests.add(&ToDeviceEvent {
                sender: UserId::new(user),
                ..message(json!({ "room_id": "!room:s", "session_ids": ["one"] }))
            });
            requests.lock().requests.len()
        };
        let of_bob = (0..=MOST_WAITING_OF_ONE).map(|_| ask("@bob:s")).last();
        assert_eq!(of_bob, Some(MOST_WAITING_OF_ONE));
        assert_eq!(
            ask("@carol:s"),
            MOST_WAITING_OF_ONE + 1,
            "nobody takes the place of all"
        );
        let of_many = (0..MOST_WAITING).map(|at| ask(&format!("@many{at}:s"))).last();
        assert_eq!(of_many, Some(MOST_WAITING));
    }

    #[test]
    fn a_device_gets_a_key_once() {
        let requests = Requests::default();
        let request = Request::of(&message(json!({ "room_id": "!room:s", "session_ids": ["one"] }))).unwrap();
        let of_another = Request {
            device: DeviceId::new("ANOTHER"),
            ..request.clone()
        };
        assert!(requests.may_give(&request, "one"));
        requests.note_given(&request, "one");
        assert!(!requests.may_give(&request, "one"));
        assert!(requests.may_give(&request, "two") && requests.may_give(&of_another, "one"));
        for at in 1..MOST_GIVEN {
            requests.note_given(&of_another, &at.to_string());
        }
        assert!(!requests.may_give(&request, "two"), "it is enough");
        let of_carol = Request {
            user: owned_user_id!("@carol:s"),
            ..request
        };
        assert!(requests.may_give(&of_carol, "two"));
    }

    #[test]
    fn only_the_event_of_coming_in_says_when_that_was() {
        let member = |now: &str, before: Option<&str>| {
            let mut event = json!({ "origin_server_ts": 5, "content": { "membership": now } });
            if let Some(before) = before {
                event["unsigned"] = json!({ "prev_content": { "membership": before } });
            }
            came_in(&event).map(Timestamp::as_millis)
        };
        assert_eq!(
            (member("join", Some("invite")), member("join", Some("knock"))),
            (Some(5), Some(5))
        );
        assert_eq!((member("join", Some("join")), member("join", None)), (None, None));
        assert_eq!(member("leave", Some("invite")), None);
    }
}
