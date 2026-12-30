// SPDX-License-Identifier: AGPL-3.0-only

//! Up to where the syncs of this device are taken
//! ([`usir_types::MatrixGateway::taken`]).
//!
//! With its own part of a sync the SDK stores the token that the next one
//! goes on from, before anybody has the items. An app that ends right then
//! would never get them. So this device notes for itself which token was the
//! last one whose items are stored, and puts the SDK's back to that when it is
//! opened: the server gives everything since then again, and the SDK takes in
//! once more what it has already.
//!
//! The server does not do that with to-device messages. It deletes them when
//! a sync goes on from a later token, and an Olm message opens only once. Those
//! that are not taken are noted as well, before anybody gets them, and the
//! first sync hands them out again. An app that ends between the SDK's
//! writing and this one loses them.
//!
//! The note is one value in the SDK's crypto store, which encrypts it.

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::lock::Mutex as AsyncMutex;
use matrix_sdk::ruma::{OwnedDeviceId, OwnedRoomId};
use matrix_sdk_base::crypto::store::{CryptoStore, CryptoStoreError, DynCryptoStore};
use matrix_sdk_base::store::{DynStateStore, StateStoreDataKey, StateStoreDataValue};
use serde::Deserialize;
use serde_json::{Value, json};
use usir_types::Result;
use usir_types::matrix::{SyncItem, SyncPosition, ToDeviceEvent};

use crate::error::stores_error;
use crate::recovery::store_error;

/// The name of the note.
const NAME: &str = "org.usir.syncs";

/// The version of what it says.
const VERSION: u64 = 1;

/// How many bytes of to-device messages it keeps: those that do not fit get
/// lost when the app ends before they are taken. They pile up while another
/// phone has the account, or when the archive cannot be written.
const MOST_WAITING: usize = 1024 * 1024;

/// Where the note is kept.
pub(crate) trait Shelf {
    fn put(&self, note: Vec<u8>) -> impl Future<Output = Result<()>> + Send;
}

impl Shelf for Arc<dyn CryptoStore<Error = CryptoStoreError> + '_> {
    async fn put(&self, note: Vec<u8>) -> Result<()> {
        let kept = self.set_custom_value(NAME, note).await;
        kept.map_err(|e| store_error("note the syncs", e))
    }
}

/// How a sync left the account, as far as the next one goes by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Stand {
    /// The token that the next one goes on from; `None` before the first.
    pub(crate) token: Option<String>,
    /// The rooms that the account is in and whose state this device has.
    pub(crate) rooms: Arc<BTreeSet<OwnedRoomId>>,
    /// The other devices of the account.
    pub(crate) devices: Arc<BTreeSet<OwnedDeviceId>>,
}

/// See the module documentation.
pub(crate) struct Syncs {
    state: Mutex<State>,
    /// Held while a note is written: the last one has the last word.
    noting: AsyncMutex<()>,
}

#[derive(Default)]
struct State {
    /// Where the next start goes back to.
    taken: Stand,
    /// Whether the note says so.
    is_noted: bool,
    /// How the last sync left it.
    last: Stand,
    position: SyncPosition,
    /// What was given out and is not taken yet, the oldest first.
    given: VecDeque<Given>,
    /// The to-device messages that were not taken before the start, until the
    /// first sync gives them out again.
    waiting: Vec<ToDeviceEvent>,
    /// Nobody got one of the SDK's answers. The next start brings that again,
    /// if it goes back to before it.
    is_broken: bool,
}

/// What one sync brought.
struct Given {
    position: SyncPosition,
    /// How it left the account, or a later one that brought nothing; `None`
    /// after one that got lost.
    stand: Option<Stand>,
    messages: Vec<ToDeviceEvent>,
}

impl Syncs {
    /// Reads what `crypto` has noted, and puts the token in `state`, the SDK's
    /// other store, back to that. To be called before the SDK reads it.
    ///
    /// Without a note, or with one that nobody can read, the syncs start from
    /// the beginning, as on a new device.
    pub(crate) async fn resume(crypto: &DynCryptoStore, state: &DynStateStore) -> Result<Self> {
        let note = crypto.get_custom_value(NAME).await;
        let note = note.map_err(|e| stores_error("read where the syncs were", &e))?;
        let (mut taken, waiting) = note.and_then(|note| read(&note)).unwrap_or_default();
        let token = state.get_kv_data(StateStoreDataKey::SyncToken).await;
        let token = token.map_err(|e| stores_error("read the sync token", &e))?;
        let token = token.and_then(StateStoreDataValue::into_sync_token);
        if token.is_none() {
            // The SDK has nothing of the syncs before either.
            taken = Stand::default();
        }
        if token != taken.token {
            let key = StateStoreDataKey::SyncToken;
            let put_back = match taken.token.clone() {
                Some(token) => state.set_kv_data(key, StateStoreDataValue::SyncToken(token)).await,
                None => state.remove_kv_data(key).await,
            };
            put_back.map_err(|e| stores_error("go back to where the syncs were", &e))?;
        }
        let state = State {
            last: taken.clone(),
            taken,
            is_noted: true,
            waiting,
            ..State::default()
        };
        Ok(Self {
            state: Mutex::new(state),
            noting: AsyncMutex::new(()),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How the last sync left the account.
    pub(crate) fn last(&self) -> Stand {
        self.state().last.clone()
    }

    /// The to-device messages that the next sync gives out before its own.
    pub(crate) fn waiting(&self) -> Vec<ToDeviceEvent> {
        self.state().waiting.clone()
    }

    /// Whether there are any.
    pub(crate) fn has_waiting(&self) -> bool {
        !self.state().waiting.is_empty()
    }

    pub(crate) fn position(&self) -> SyncPosition {
        self.state().position
    }

    /// The SDK has taken in an answer that nobody got. From now on a start
    /// goes back to before that.
    pub(crate) fn lost_one(&self) {
        self.state().is_broken = true;
    }

    /// A sync is about to give out `items` and has left the account as
    /// `stand` says. When this fails, nothing has changed.
    pub(crate) async fn give(&self, shelf: &impl Shelf, stand: Stand, items: &[SyncItem]) -> Result<()> {
        let messages = items.iter().filter_map(|item| match item {
            SyncItem::ToDevice(message) => Some(message.clone()),
            _ => None,
        });
        let messages: Vec<ToDeviceEvent> = messages.collect();
        let _one_at_a_time = self.noting.lock().await;
        if !messages.is_empty() {
            let note = self.state().note(&messages);
            shelf.put(note).await?;
            self.state().is_noted = true;
        }
        let mut state = self.state();
        state.waiting.clear();
        state.give(stand, messages, items.is_empty());
        Ok(())
    }

    /// What was given out up to `position` is stored.
    pub(crate) async fn take(&self, shelf: &impl Shelf, position: SyncPosition) -> Result<()> {
        let _one_at_a_time = self.noting.lock().await;
        let note = {
            let mut state = self.state();
            state.take(position);
            if state.is_noted {
                return Ok(());
            }
            state.note(&[])
        };
        shelf.put(note).await?;
        self.state().is_noted = true;
        Ok(())
    }
}

impl State {
    fn give(&mut self, stand: Stand, messages: Vec<ToDeviceEvent>, is_empty: bool) {
        self.last = stand.clone();
        let stand = (!self.is_broken).then_some(stand);
        if !is_empty {
            self.position = self.position.following();
            self.given.push_back(Given {
                position: self.position,
                stand,
                messages,
            });
        } else if let Some(stand) = stand {
            // There is nothing to store before a start goes on from here.
            match self.given.back_mut() {
                Some(last) => last.stand = Some(stand),
                None => self.go_on_from(stand),
            }
        }
    }

    fn take(&mut self, position: SyncPosition) {
        while let Some(given) = self.given.pop_front_if(|given| given.position <= position) {
            self.is_noted &= given.messages.is_empty();
            if let Some(stand) = given.stand {
                self.go_on_from(stand);
            }
        }
    }

    fn go_on_from(&mut self, stand: Stand) {
        self.is_noted &= self.taken == stand;
        self.taken = stand;
    }

    /// The note, when `more` is about to be given out.
    fn note(&self, more: &[ToDeviceEvent]) -> Vec<u8> {
        let waiting = self.given.iter().flat_map(|given| &given.messages).chain(more);
        let mut left = MOST_WAITING;
        let waiting = waiting.map_while(|message| {
            let message = serde_json::to_value(message).ok()?;
            left = left.checked_sub(message.to_string().len())?;
            Some(message)
        });
        let waiting: Vec<Value> = waiting.collect();
        let Stand { token, rooms, devices } = &self.taken;
        let note = json!({
            "v": VERSION,
            "token": token,
            "rooms": **rooms,
            "devices": **devices,
            "waiting": waiting,
        });
        note.to_string().into_bytes()
    }
}

/// What [`State::note`] wrote; `None` for anything else.
fn read(note: &[u8]) -> Option<(Stand, Vec<ToDeviceEvent>)> {
    #[derive(Deserialize)]
    struct Note {
        v: u64,
        token: Option<String>,
        rooms: BTreeSet<OwnedRoomId>,
        devices: BTreeSet<OwnedDeviceId>,
        waiting: Vec<Value>,
    }
    let note: Note = serde_json::from_slice(note).ok()?;
    let stand = Stand {
        token: note.token,
        rooms: Arc::new(note.rooms),
        devices: Arc::new(note.devices),
    };
    let waiting = note.waiting.into_iter().map(serde_json::from_value);
    (note.v == VERSION).then(|| (stand, waiting.flatten().collect()))
}

#[cfg(test)]
mod tests {
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::store::IntoStateStore;
    use usir_testkit::block_on;
    use usir_types::{UserId, UsirError};

    use super::*;

    /// The SDK's stores of a device.
    struct Device {
        crypto: Arc<DynCryptoStore>,
        state: Arc<DynStateStore>,
    }

    impl Device {
        fn new() -> Self {
            Self {
                crypto: MemoryStore::new().into_crypto_store(),
                state: matrix_sdk_base::store::MemoryStore::new().into_state_store(),
            }
        }

        /// Its app starts.
        async fn open(&self) -> Syncs {
            Syncs::resume(&*self.crypto, &*self.state).await.unwrap()
        }

        /// The SDK's token.
        async fn token(&self) -> Option<String> {
            let token = self.state.get_kv_data(StateStoreDataKey::SyncToken).await.unwrap();
            token.and_then(StateStoreDataValue::into_sync_token)
        }

        /// The SDK takes in a sync that ends at `token`.
        async fn sync(&self, token: &str) {
            let token = StateStoreDataValue::SyncToken(token.to_owned());
            let stored = self.state.set_kv_data(StateStoreDataKey::SyncToken, token).await;
            stored.unwrap();
        }

        /// A sync that ends at `token`, in the rooms `rooms`, gives out
        /// `items`. Returns the position after it.
        async fn give(&self, syncs: &Syncs, token: &str, rooms: &[&str], items: &[SyncItem]) -> SyncPosition {
            self.sync(token).await;
            syncs.give(&self.crypto, stand(token, rooms), items).await.unwrap();
            syncs.position()
        }

        async fn put_note(&self, note: &str) {
            let note = note.as_bytes().to_vec();
            self.crypto.set_custom_value(NAME, note).await.unwrap();
        }
    }

    /// The store cannot be written.
    struct Full;

    impl Shelf for Full {
        async fn put(&self, _: Vec<u8>) -> Result<()> {
            Err(UsirError::internal("the disk is full"))
        }
    }

    fn stand(token: &str, rooms: &[&str]) -> Stand {
        let rooms = rooms.iter().map(|room| OwnedRoomId::try_from(*room).unwrap());
        Stand {
            token: Some(token.to_owned()),
            rooms: Arc::new(rooms.collect()),
            devices: Arc::new(BTreeSet::from(["TABLET".into()])),
        }
    }

    fn message(text: &str) -> SyncItem {
        SyncItem::ToDevice(ToDeviceEvent {
            sender: UserId::new("@bob:s"),
            sender_device: None,
            sender_key: None,
            sender_master_key: None,
            event_type: "org.usir.test".to_owned(),
            content: json!({ "text": text }),
        })
    }

    fn texts(messages: &[ToDeviceEvent]) -> Vec<&str> {
        let texts = messages.iter().map(|message| message.content["text"].as_str());
        texts.map(|text| text.unwrap()).collect()
    }

    /// Something that a sync gives out besides to-device messages.
    const NEWS: SyncItem = SyncItem::OwnDevices;

    #[test]
    fn a_start_goes_back_to_what_is_stored() {
        block_on(async {
            let device = Device::new();
            let syncs = device.open().await;
            assert_eq!(syncs.last(), Stand::default());
            let first = device.give(&syncs, "s1", &["!a:s"], &[NEWS]).await;
            let second = device.give(&syncs, "s2", &["!a:s", "!b:s"], &[NEWS]).await;
            assert!(first < second);
            assert_eq!(syncs.last(), stand("s2", &["!a:s", "!b:s"]));
            syncs.take(&device.crypto, first).await.unwrap();

            let syncs = device.open().await;
            assert_eq!(syncs.last(), stand("s1", &["!a:s"]));
            assert_eq!(device.token().await.as_deref(), Some("s1"));
            // Once more, and this time it is stored. What was taken before
            // changes nothing.
            let second = device.give(&syncs, "s3", &["!b:s"], &[NEWS]).await;
            syncs.take(&device.crypto, second).await.unwrap();
            syncs.take(&device.crypto, SyncPosition::default()).await.unwrap();
            let syncs = device.open().await;
            assert_eq!(syncs.last(), stand("s3", &["!b:s"]));
            assert_eq!(device.token().await.as_deref(), Some("s3"));
        });
    }

    /// There is nothing to store of a sync that brought nothing. So the next
    /// time that something is taken, a start goes on from there.
    #[test]
    fn empty_syncs_go_along_with_the_one_before() {
        block_on(async {
            let device = Device::new();
            let syncs = device.open().await;
            let before = device.give(&syncs, "s1", &[], &[]).await;
            assert_eq!(before, SyncPosition::default());
            let position = device.give(&syncs, "s2", &[], &[NEWS]).await;
            assert_eq!(device.give(&syncs, "s3", &[], &[]).await, position);
            // Nobody has stored the second.
            syncs.take(&device.crypto, before).await.unwrap();
            assert_eq!(device.open().await.last(), stand("s1", &[]));
            syncs.take(&device.crypto, position).await.unwrap();
            assert_eq!(device.open().await.last(), stand("s3", &[]));
        });
    }

    /// Whoever has no note, or one that says nothing, starts from the
    /// beginning: a later token would leave out what nobody has.
    #[test]
    fn without_a_note_the_syncs_start_from_the_beginning() {
        block_on(async {
            let later = r#"{"v":2,"token":"s1","rooms":[],"devices":[],"waiting":[]}"#;
            for note in [None, Some("{"), Some("{}"), Some(later)] {
                let device = Device::new();
                device.sync("s9").await;
                if let Some(note) = note {
                    device.put_note(note).await;
                }
                assert_eq!(device.open().await.last(), Stand::default(), "{note:?}");
                assert_eq!(device.token().await, None, "{note:?}");
            }

            // The SDK has lost its other store.
            let device = Device::new();
            device
                .put_note(r#"{"v":1,"token":"s1","rooms":["!a:s"],"devices":[],"waiting":[]}"#)
                .await;
            assert_eq!(device.open().await.last(), Stand::default());
            assert_eq!(device.token().await, None);
        });
    }

    #[test]
    fn to_device_messages_are_kept_until_they_are_taken() {
        block_on(async {
            let device = Device::new();
            let syncs = device.open().await;
            let first = device.give(&syncs, "s1", &[], &[message("one"), NEWS]).await;
            device.give(&syncs, "s2", &[], &[message("two")]).await;
            syncs.take(&device.crypto, first).await.unwrap();
            device
                .give(&syncs, "s3", &[], &[message("three"), message("four")])
                .await;

            let syncs = device.open().await;
            assert_eq!(syncs.last(), stand("s1", &[]));
            assert_eq!(texts(&syncs.waiting()), ["two", "three", "four"]);
            // The first sync gives them out before its own.
            let mut items: Vec<SyncItem> = syncs.waiting().into_iter().map(SyncItem::ToDevice).collect();
            items.push(message("five"));
            let position = device.give(&syncs, "s4", &[], &items).await;
            assert_eq!(syncs.waiting(), []);
            let again = device.open().await;
            assert_eq!(texts(&again.waiting()), ["two", "three", "four", "five"]);
            syncs.take(&device.crypto, position).await.unwrap();
            assert_eq!(device.open().await.waiting(), []);
        });
    }

    /// Nobody gets a message that would be lost if the app ended now.
    #[test]
    fn what_cannot_be_noted_is_not_given_out() {
        block_on(async {
            let device = Device::new();
            device.sync("s1").await;
            device
                .put_note(r#"{"v":1,"token":"s1","rooms":[],"devices":["TABLET"],"waiting":[]}"#)
                .await;
            let syncs = device.open().await;
            let refused = syncs.give(&Full, stand("s2", &[]), &[message("one")]).await;
            refused.unwrap_err();
            assert_eq!(syncs.last(), stand("s1", &[]));
            assert_eq!(syncs.position(), SyncPosition::default());
            let position = device.give(&syncs, "s2", &[], &[message("one")]).await;

            // That it is stored can be said again.
            syncs.take(&Full, position).await.unwrap_err();
            assert_eq!(texts(&device.open().await.waiting()), ["one"]);
            syncs.take(&device.crypto, position).await.unwrap();
            let again = device.open().await;
            assert_eq!((again.last(), again.waiting()), (stand("s2", &[]), vec![]));
        });
    }

    /// The SDK took in an answer and nobody got what it brought: the next
    /// start goes back to before that, whatever is stored of the later ones.
    #[test]
    fn an_answer_that_got_lost_comes_again() {
        block_on(async {
            let device = Device::new();
            let syncs = device.open().await;
            let position = device.give(&syncs, "s1", &[], &[NEWS]).await;
            syncs.take(&device.crypto, position).await.unwrap();
            device.sync("s2").await;
            syncs.lost_one();
            let position = device.give(&syncs, "s3", &[], &[message("one")]).await;
            device.give(&syncs, "s4", &[], &[]).await;
            syncs.take(&device.crypto, position).await.unwrap();
            assert_eq!(syncs.last(), stand("s4", &[]));
            let again = device.open().await;
            assert_eq!((again.last(), again.waiting()), (stand("s1", &[]), vec![]));
        });
    }

    #[test]
    fn the_messages_are_kept_up_to_a_limit() {
        block_on(async {
            let device = Device::new();
            let syncs = device.open().await;
            let long = "x".repeat(MOST_WAITING * 2 / 5);
            let texts = [1, 2, 3].map(|n| format!("{n}{long}"));
            let messages: Vec<SyncItem> = texts.iter().map(|text| message(text)).collect();
            device.give(&syncs, "s1", &[], &messages[..1]).await;
            device.give(&syncs, "s2", &[], &messages[1..]).await;
            assert_eq!(super::tests::texts(&device.open().await.waiting()), texts[..2]);
        });
    }

    /// The next version of the app reads what this one has written.
    #[test]
    fn the_note_keeps_its_format() {
        let mut state = State::default();
        state.give(stand("s1", &["!b:s", "!a:s"]), Vec::new(), true);
        let message = json!({
            "sender": "@bob:s",
            "sender_device": "PHONE",
            "sender_key": "key",
            "sender_master_key": "master key",
            "event_type": "org.usir.test",
            "content": { "n": 1 },
        });
        let more: ToDeviceEvent = serde_json::from_value(message.clone()).unwrap();
        let expected = json!({
            "v": 1,
            "token": "s1",
            "rooms": ["!a:s", "!b:s"],
            "devices": ["TABLET"],
            "waiting": [message],
        });
        let note = state.note(std::slice::from_ref(&more));
        assert_eq!(serde_json::from_slice::<Value>(&note).unwrap(), expected);
        assert_eq!(read(&note), Some((stand("s1", &["!a:s", "!b:s"]), vec![more])));
    }
}
