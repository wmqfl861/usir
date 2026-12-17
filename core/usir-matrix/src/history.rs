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

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use serde_json::{Value, json};
use usir_types::{Clock, Timestamp};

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

    /// Adds the gap of a sync whose timeline of `room` was limited. Beyond
    /// [`MAX_GAPS`], the two oldest become one that spans both, with the
    /// events between them that this device did get in a sync.
    pub(crate) async fn add_gap(
        &self,
        store: &DynCryptoStore,
        room: &RoomId,
        gap: Gap,
    ) -> Result<(), CryptoStoreError> {
        let _one_at_a_time = self.gaps.lock().await;
        let mut gaps = load_gaps(store, room).await?;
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
/// first event it gave (`from`) never came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Gap {
    /// Where paging back starts: the limited timeline's `prev_batch`, or
    /// where an earlier history invite stopped.
    pub(crate) from: String,
    /// Where paging back ends: the `since` token of that sync; `None` for
    /// the first sync of this device, whose gap reaches back to the start
    /// of the room.
    pub(crate) to: Option<String>,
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
    Ok(items
        .iter()
        .filter_map(|item| {
            Some(Gap {
                from: item.get("from")?.as_str()?.to_owned(),
                to: item.get("to").and_then(Value::as_str).map(str::to_owned),
            })
        })
        .collect())
}

async fn store_gaps(store: &DynCryptoStore, room: &RoomId, gaps: &[Gap]) -> Result<(), CryptoStoreError> {
    if gaps.is_empty() {
        return store.remove_custom_value(&gaps_key(room)).await;
    }
    let items: Vec<Value> = gaps
        .iter()
        .map(|gap| json!({ "from": gap.from, "to": gap.to }))
        .collect();
    store
        .set_custom_value(&gaps_key(room), Value::Array(items).to_string().into_bytes())
        .await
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

    fn gap(from: &str, to: Option<&str>) -> Gap {
        Gap {
            from: from.to_owned(),
            to: to.map(str::to_owned),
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
