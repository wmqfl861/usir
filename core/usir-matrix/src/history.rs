// SPDX-License-Identifier: AGPL-3.0-only

//! Which Megolm sessions the key bundle of a history invite holds
//! (`MatrixGateway::invite_with_history`, issue #214): the sessions this
//! device has seen used at or after the caller's cutoff.
//!
//! matrix-sdk 0.21 builds the bundle from every session of the room in the
//! crypto store (`build_room_key_bundle`, through
//! `get_inbound_group_sessions_by_room_id`), so a bundle grows with the age
//! of the room: about 529 bytes a session, 5.5 MB a year in a busy channel
//! (verification 05). The crypto store wrapper answers that query with the
//! sessions this module lets through, and with none outside a history
//! invite.
//!
//! For each session the crypto store keeps, as a custom value, the latest
//! time this device saw it used: the `origin_server_ts` of the encrypted
//! messages it got in a sync, fetched, or paged back to; for its own room
//! keys, the time it encrypted a message with them; and for a session it
//! took from a key bundle when it joined, the time it took it. Messages
//! that used such a session are older than that, so the cutoff keeps them
//! as long as the session itself. The last two go by the configured clock;
//! without one they get no time. Sessions from a key backup get no time
//! either: the SDK downloads the room's whole backup before it builds a
//! bundle, and those sessions would bring every old message back.
//!
//! A sync gives at most a few events of each room (Synapse: 10) and marks
//! its timeline `limited` when there were more, as after a phone was
//! offline or during a burst of messages; their room keys still arrive.
//! Each such gap is kept per room ([`Gap`]) until a history invite pages
//! back through it (`/messages`) as far as its cutoff, so that the
//! sessions of messages this device never got in a sync count too (#295).
//!
//! The SDK also picks the devices that get the bundle, inside its invite:
//! those that the invitee's identity vouches for at that moment. When the
//! caller expects a certain identity, the invite runs in
//! [`handing_over_to`], where the crypto store wrapper gives out no other
//! identity of the invitee ([`check_invitee`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::sync::Timeline;
use matrix_sdk_base::crypto::UserIdentityData;
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use serde_json::{Value, json};
use usir_types::matrix::TimelineGap;
use usir_types::{Clock, MasterKey, Timestamp};

use crate::key_rules::{Refusal, master_key_of};

/// The cutoffs of the history invites in progress, the clock for sessions
/// taken from key bundles, and the gaps that syncs left.
pub(crate) struct History {
    clock: Option<Arc<dyn Clock>>,
    cutoffs: Mutex<HashMap<OwnedRoomId, Timestamp>>,
    /// Held while a room's list of gaps is read and written back: a sync
    /// adds to it while a history invite pages through it.
    gaps: AsyncMutex<()>,
}

impl History {
    pub(crate) fn new(clock: Option<Arc<dyn Clock>>) -> Self {
        Self {
            clock,
            cutoffs: Mutex::new(HashMap::new()),
            gaps: AsyncMutex::new(()),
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

    /// The gaps that syncs left in `room`'s timeline, oldest first.
    pub(crate) async fn gaps(&self, store: &DynCryptoStore, room: &RoomId) -> Result<Vec<Gap>, CryptoStoreError> {
        let _one_at_a_time = self.gaps.lock().await;
        load_gaps(store, room).await
    }

    /// Adds the gap of a sync whose timeline of `room` was limited. After a
    /// restart the syncs may go on from an earlier token again
    /// ([`crate::syncs`]): it takes the place of one that goes back to the
    /// same token, and of those that came later. Beyond [`MAX_GAPS`], the two
    /// oldest become one that spans both, with the events between them that
    /// this device did get in a sync.
    pub(crate) async fn add_gap(
        &self,
        store: &DynCryptoStore,
        room: &RoomId,
        gap: Gap,
    ) -> Result<(), CryptoStoreError> {
        let _one_at_a_time = self.gaps.lock().await;
        let mut gaps = load_gaps(store, room).await?;
        if let Some(again) = gaps.iter().position(|known| known.to == gap.to) {
            gaps.truncate(again);
        }
        gaps.push(gap);
        if gaps.len() > MAX_GAPS {
            let oldest = gaps.remove(0);
            gaps[0].to = oldest.to;
        }
        store_gaps(store, room, &gaps).await
    }

    /// Replaces `gap` of `room` with what is left of it after paging back:
    /// `None` when it is filled.
    pub(crate) async fn update_gap(
        &self,
        store: &DynCryptoStore,
        room: &RoomId,
        gap: &Gap,
        left: Option<Gap>,
    ) -> Result<(), CryptoStoreError> {
        let _one_at_a_time = self.gaps.lock().await;
        let mut gaps = load_gaps(store, room).await?;
        let Some(position) = gaps.iter().position(|g| g == gap) else {
            return Ok(());
        };
        match left {
            Some(left) => gaps[position] = left,
            None => {
                gaps.remove(position);
            }
        }
        store_gaps(store, room, &gaps).await
    }
}

/// The most gaps kept per room.
pub(crate) const MAX_GAPS: usize = 32;

/// A stretch of a room's timeline that a sync left out: its timeline was
/// limited, so the events after the previous sync (`to`) and before the
/// first event it gave never came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Gap {
    /// Where paging back starts ([`Gap::left_by`]), or where an earlier
    /// request stopped.
    pub(crate) from: String,
    /// Where paging back ends: the `since` token of that sync; `None` for
    /// the first sync of this device, whose gap reaches back to the start
    /// of the room.
    pub(crate) to: Option<String>,
    /// The events from `from` back that are not missing: the sync gave them.
    pub(crate) known: Vec<OwnedEventId>,
}

impl Gap {
    /// What a sync that ended at the token `end` left out of a room before
    /// this `timeline`, as far back as the token `to`, or to the start of the
    /// room. `None` when it left nothing out.
    ///
    /// Without `to` the server puts the timeline together by the place of the
    /// events in the room, but its `prev_batch` says only when the first of
    /// them reached the server. What that has fetched from another server
    /// since somebody asked for it carries the numbers of a time before all
    /// others, and in no order that helps: some of it would be on the wrong
    /// side of the token, and nobody would hear that it is missing (#1135).
    /// From the end of the sync on nothing is.
    pub(crate) fn left_by(timeline: &Timeline, to: Option<&str>, end: &str) -> Option<Self> {
        let before = timeline.prev_batch.as_ref().filter(|_| timeline.limited)?;
        Some(match to {
            Some(to) => Self {
                from: before.clone(),
                to: Some(to.to_owned()),
                known: Vec::new(),
            },
            None => Self {
                from: end.to_owned(),
                to: None,
                known: ids(&timeline.events).map(ToOwned::to_owned).collect(),
            },
        })
    }

    /// The gap as whoever keeps the messages of the room stores it.
    pub(crate) fn to_text(&self) -> TimelineGap {
        TimelineGap::new(self.to_json().to_string())
    }

    /// The gap behind such a text; `None` for any other text.
    pub(crate) fn from_text(text: &TimelineGap) -> Option<Self> {
        Self::from_json(&serde_json::from_str(text.as_str()).ok()?)
    }

    /// Everything from the beginning of this one to the end of `later`.
    pub(crate) fn up_to(self, later: Self) -> Self {
        Self {
            from: later.from,
            to: self.to,
            known: later.known,
        }
    }

    fn to_json(&self) -> Value {
        let mut json = json!({ "from": self.from, "to": self.to });
        if !self.known.is_empty() {
            json["known"] = json!(self.known);
        }
        json
    }

    fn from_json(json: &Value) -> Option<Self> {
        let known = json.get("known").and_then(Value::as_array).into_iter().flatten();
        Some(Self {
            from: json.get("from")?.as_str()?.to_owned(),
            to: json.get("to").and_then(Value::as_str).map(str::to_owned),
            known: known.filter_map(|event| event.as_str()?.try_into().ok()).collect(),
        })
    }
}

/// The IDs of these events.
pub(crate) fn ids(events: &[TimelineEvent]) -> impl Iterator<Item = &EventId> {
    events.iter().filter_map(TimelineEvent::event_id)
}

/// What paging back through a gap does after a page.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AfterPage {
    /// The gap is filled: the server has nothing more in it.
    Filled,
    /// Go on from this token.
    Next(String),
    /// The page held only messages older than the cutoff: what is left of
    /// the gap starts at this token, and paging stops, older gaps being
    /// older still.
    Reached(String),
}

/// The step after a page that started at `from`, ended at `end` (absent
/// when the server has nothing more) and whose newest message is
/// `newest`, for a history invite with the cutoff `since`. A page without
/// messages tells nothing about times, and paging goes on.
pub(crate) fn after_page(from: &str, end: Option<String>, newest: Option<Timestamp>, since: Timestamp) -> AfterPage {
    match end {
        Some(end) if end != from => {
            if newest.is_some_and(|newest| newest < since) {
                AfterPage::Reached(end)
            } else {
                AfterPage::Next(end)
            }
        }
        _ => AfterPage::Filled,
    }
}

fn gaps_key(room: &RoomId) -> String {
    format!("org.usir.history_gaps|{room}")
}

/// The stored gaps of `room`; none when the value is missing or unreadable.
async fn load_gaps(store: &DynCryptoStore, room: &RoomId) -> Result<Vec<Gap>, CryptoStoreError> {
    let Some(bytes) = store.get_custom_value(&gaps_key(room)).await? else {
        return Ok(Vec::new());
    };
    let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(Vec::new());
    };
    Ok(items.iter().filter_map(Gap::from_json).collect())
}

async fn store_gaps(store: &DynCryptoStore, room: &RoomId, gaps: &[Gap]) -> Result<(), CryptoStoreError> {
    if gaps.is_empty() {
        return store.remove_custom_value(&gaps_key(room)).await;
    }
    let items = gaps.iter().map(Gap::to_json).collect();
    store
        .set_custom_value(&gaps_key(room), Value::Array(items).to_string().into_bytes())
        .await
}

/// The account that a history invite is for, with the master key it must
/// have.
struct Invitee {
    user: OwnedUserId,
    master_key: MasterKey,
    refused: Cell<bool>,
}

tokio::task_local! {
    /// Seen only by the task that sends the invite, so a sync that runs
    /// meanwhile still takes in what the server says about the invitee.
    static INVITEE: Invitee;
}

/// Runs `invite`, which hands history to `user`, and lets it see no other
/// identity of `user` than the one with `master_key`. Also answers whether
/// it asked for the identity while `user` had another one or none; the
/// invite has failed then.
pub(crate) async fn handing_over_to<F: Future>(
    user: OwnedUserId,
    master_key: MasterKey,
    invite: F,
) -> (F::Output, bool) {
    let invitee = Invitee {
        user,
        master_key,
        refused: Cell::new(false),
    };
    INVITEE
        .scope(invitee, async {
            let answer = invite.await;
            (answer, INVITEE.with(|invitee| invitee.refused.get()))
        })
        .await
}

/// Fails when this task is handing history to `user` and `identity`, what
/// the crypto store has for it now, is not the expected one.
pub(crate) fn check_invitee(user: &UserId, identity: Option<&UserIdentityData>) -> Result<(), CryptoStoreError> {
    let refused = INVITEE.try_with(|invitee| {
        let other = invitee.user == user && identity.and_then(master_key_of).as_ref() != Some(&invitee.master_key);
        invitee.refused.set(invitee.refused.get() || other);
        other
    });
    if refused.unwrap_or(false) {
        return Err(CryptoStoreError::backend(Refusal::PeerKey));
    }
    Ok(())
}

tokio::task_local! {
    /// This task imports room keys that say nothing about when they were
    /// used.
    static IMPORTING: ();
}

/// Runs `import`, which stores room keys from an old key backup or a file.
/// They get no time of use from it, as those from the current key backup get
/// none: matrix-sdk keeps the sender data of a session from a key bundle when
/// it takes an earlier message index for it, and the crypto store wrapper
/// would take it for one that came in a bundle just now.
pub(crate) async fn importing<F: Future>(import: F) -> F::Output {
    IMPORTING.scope((), import).await
}

/// Whether this task runs within [`importing`].
pub(crate) fn is_importing() -> bool {
    IMPORTING.try_with(|()| ()).is_ok()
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
    use matrix_sdk::ruma::api::client::keys::get_keys;
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{owned_user_id, room_id};
    use matrix_sdk_base::crypto::store::{CryptoStore, IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::crypto::{OlmMachine, OlmMachineBuilder};
    use matrix_sdk_base::store::IntoStateStore;

    use super::*;
    use crate::given_keys::GivenKeys;
    use crate::stores::KeyRuleCryptoStore;

    /// The server shows `user` with new cross-signing keys to the device
    /// whose crypto store is `store`. Returns the master key.
    async fn show_new_identity(store: &Arc<DynCryptoStore>, user: &OwnedUserId) -> MasterKey {
        let theirs = OlmMachine::new(user, "THEIRDEVICE".into()).await;
        let made = theirs.bootstrap_cross_signing(false).await.unwrap();
        let keys = made.upload_signing_keys_req;
        let ours = OlmMachineBuilder::new(&owned_user_id!("@alice:s"), "ALICEDEVICE".into())
            .with_crypto_store(Arc::clone(store))
            .build()
            .await
            .unwrap();
        let (request, _) = ours.query_keys_for_users([&**user]);
        let mut response = get_keys::v3::Response::new();
        let master = Raw::new(&keys.master_key.unwrap()).unwrap();
        let self_signing = Raw::new(&keys.self_signing_key.unwrap()).unwrap();
        response.master_keys.insert(user.clone(), master.cast_unchecked());
        response
            .self_signing_keys
            .insert(user.clone(), self_signing.cast_unchecked());
        response.device_keys.insert(user.clone(), Default::default());
        ours.mark_request_as_sent(&request, &response).await.unwrap();
        let shown = store.get_user_identity(user).await.unwrap();
        shown.as_ref().and_then(master_key_of).unwrap()
    }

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

    fn gap(from: &str, to: Option<&str>) -> Gap {
        Gap {
            from: from.to_owned(),
            to: to.map(str::to_owned),
            known: Vec::new(),
        }
    }

    /// The gap of a first sync that ended at `from` and gave these events.
    fn first_gap(from: &str, known: &[&str]) -> Gap {
        let known = known.iter().map(|event| (*event).try_into().unwrap());
        Gap {
            known: known.collect(),
            ..gap(from, None)
        }
    }

    #[test]
    fn gaps_are_kept_per_room_until_filled() {
        usir_testkit::block_on(async {
            let store = MemoryStore::new().into_crypto_store();
            let history = History::new(None);
            let room = room_id!("!r:s");
            assert_eq!(history.gaps(&*store, room).await.unwrap(), Vec::new());
            history.add_gap(&*store, room, gap("p1", None)).await.unwrap();
            history.add_gap(&*store, room, gap("p2", Some("s1"))).await.unwrap();
            assert_eq!(
                history.gaps(&*store, room).await.unwrap(),
                vec![gap("p1", None), gap("p2", Some("s1"))]
            );
            assert_eq!(history.gaps(&*store, room_id!("!other:s")).await.unwrap(), Vec::new());

            let paged = gap("e2", Some("s1"));
            history
                .update_gap(&*store, room, &gap("p2", Some("s1")), Some(paged.clone()))
                .await
                .unwrap();
            assert_eq!(
                history.gaps(&*store, room).await.unwrap(),
                vec![gap("p1", None), paged.clone()]
            );
            history
                .update_gap(&*store, room, &gap("not-a-gap", None), None)
                .await
                .unwrap();
            assert_eq!(history.gaps(&*store, room).await.unwrap().len(), 2);
            history.update_gap(&*store, room, &paged, None).await.unwrap();
            history.update_gap(&*store, room, &gap("p1", None), None).await.unwrap();
            assert_eq!(history.gaps(&*store, room).await.unwrap(), Vec::new());
            assert_eq!(store.get_custom_value(&gaps_key(room)).await.unwrap(), None);
        });
    }

    #[test]
    fn a_gap_covers_those_since_the_same_token() {
        usir_testkit::block_on(async {
            let store = MemoryStore::new().into_crypto_store();
            let history = History::new(None);
            let room = room_id!("!r:s");
            for (from, to) in [("p1", "s1"), ("p2", "s2"), ("p3", "s3"), ("p4", "s2")] {
                history.add_gap(&*store, room, gap(from, Some(to))).await.unwrap();
            }
            assert_eq!(
                history.gaps(&*store, room).await.unwrap(),
                vec![gap("p1", Some("s1")), gap("p4", Some("s2"))]
            );
        });
    }

    #[test]
    fn a_gap_comes_back_from_its_text() {
        for gap in [gap("p1", None), gap("p2", Some("s1")), first_gap("s1", &["$1", "$2"])] {
            assert_eq!(Gap::from_text(&gap.to_text()), Some(gap));
        }
        for text in ["", "p1", "[]", r#"{"to":"s1"}"#, r#"{"from":1}"#] {
            assert_eq!(Gap::from_text(&TimelineGap::new(text)), None, "{text}");
        }
    }

    #[test]
    fn two_gaps_are_one_from_the_later_to_the_earlier() {
        let (first, second) = (first_gap("s1", &["$1", "$2"]), gap("p2", Some("s1")));
        assert_eq!(first.clone().up_to(second), gap("p2", None));
        // The account left the room and came back.
        assert_eq!(gap("p1", Some("s0")).up_to(first), {
            let joined = first_gap("s1", &["$1", "$2"]);
            Gap {
                to: Some("s0".to_owned()),
                ..joined
            }
        });
    }

    #[test]
    fn the_oldest_gaps_merge_beyond_the_limit() {
        usir_testkit::block_on(async {
            let store = MemoryStore::new().into_crypto_store();
            let history = History::new(None);
            let room = room_id!("!r:s");
            for n in 0..=MAX_GAPS {
                let to = (n > 0).then(|| format!("s{n}"));
                history
                    .add_gap(&*store, room, gap(&format!("p{n}"), to.as_deref()))
                    .await
                    .unwrap();
            }
            let gaps = history.gaps(&*store, room).await.unwrap();
            assert_eq!(gaps.len(), MAX_GAPS);
            assert_eq!(gaps[0], gap("p1", None), "spans the two oldest");
            assert_eq!(gaps[1], gap("p2", Some("s2")));
            assert_eq!(
                gaps[MAX_GAPS - 1],
                gap(&format!("p{MAX_GAPS}"), Some(&format!("s{MAX_GAPS}")))
            );
        });
    }

    #[test]
    fn paging_stops_at_the_cutoff_or_the_end_of_the_gap() {
        let since = Timestamp::from_millis(100);
        let at = |ms| Some(Timestamp::from_millis(ms));
        let end = || Some("e1".to_owned());
        assert_eq!(after_page("p1", None, at(500), since), AfterPage::Filled);
        assert_eq!(
            after_page("p1", Some("p1".to_owned()), at(500), since),
            AfterPage::Filled,
            "no progress"
        );
        assert_eq!(
            after_page("p1", end(), at(500), since),
            AfterPage::Next("e1".to_owned())
        );
        assert_eq!(
            after_page("p1", end(), at(100), since),
            AfterPage::Next("e1".to_owned()),
            "a message at the cutoff counts"
        );
        assert_eq!(
            after_page("p1", end(), None, since),
            AfterPage::Next("e1".to_owned()),
            "an empty page"
        );
        assert_eq!(
            after_page("p1", end(), at(99), since),
            AfterPage::Reached("e1".to_owned())
        );
        assert_eq!(after_page("p1", None, at(99), since), AfterPage::Filled);
    }

    /// Within a history invite that expects one identity of the invitee, the
    /// crypto store gives out no other one of that account; other accounts
    /// and other tasks see what is there.
    #[tokio::test]
    async fn a_history_invite_sees_only_the_expected_identity() {
        let inner = MemoryStore::new().into_crypto_store();
        let store = KeyRuleCryptoStore {
            inner: Arc::clone(&inner),
            state: matrix_sdk_base::store::MemoryStore::new().into_state_store(),
            rules: Arc::default(),
            history: Arc::new(History::new(None)),
            pause: Arc::default(),
            handed_out: Arc::default(),
            secret_requests: Arc::default(),
            arrivals: Arc::default(),
            key_rooms: Arc::default(),
            outdated: Arc::default(),
            given_keys: GivenKeys::default(),
        };
        let (dave, erin) = (owned_user_id!("@dave:s"), owned_user_id!("@erin:s"));
        let first = show_new_identity(&inner, &dave).await;
        let erins = show_new_identity(&inner, &erin).await;

        let read = async |user: &OwnedUserId| {
            let identity = store.get_user_identity(user).await;
            identity.map(|identity| identity.as_ref().and_then(master_key_of))
        };
        let (seen, refused) = handing_over_to(dave.clone(), first.clone(), async {
            (read(&dave).await.unwrap(), read(&erin).await.unwrap())
        })
        .await;
        assert_eq!(seen, (Some(first.clone()), Some(erins)));
        assert!(!refused);

        // The server replaces the identity after the caller looked at it.
        let second = show_new_identity(&inner, &dave).await;
        let (seen, refused) = handing_over_to(dave.clone(), first.clone(), async {
            (read(&dave).await.is_err(), read(&erin).await.is_ok())
        })
        .await;
        assert_eq!((seen, refused), ((true, true), true));
        assert_eq!(read(&dave).await.unwrap(), Some(second), "outside of the invite");

        let nobody = owned_user_id!("@frank:s");
        let (seen, refused) = handing_over_to(nobody.clone(), first, async { read(&nobody).await.is_err() }).await;
        assert_eq!((seen, refused), (true, true), "an account without an identity");
    }

    #[test]
    fn unreadable_gaps_count_as_none() {
        usir_testkit::block_on(async {
            let store = MemoryStore::new().into_crypto_store();
            let history = History::new(None);
            let room = room_id!("!r:s");
            store
                .set_custom_value(&gaps_key(room), b"not json".to_vec())
                .await
                .unwrap();
            assert_eq!(history.gaps(&*store, room).await.unwrap(), Vec::new());
            history.add_gap(&*store, room, gap("p1", Some("s1"))).await.unwrap();
            assert_eq!(history.gaps(&*store, room).await.unwrap(), vec![gap("p1", Some("s1"))]);
        });
    }
}
