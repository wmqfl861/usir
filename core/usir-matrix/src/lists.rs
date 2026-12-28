// SPDX-License-Identifier: AGPL-3.0-only

//! The lists of the members of the rooms.
//!
//! Of a room that is new to this device a sync names only the members who
//! wrote what it brings (lazy loading). With all those of a few large
//! communities the first sync of a new phone took a minute. From then on the
//! syncs tell of everybody who comes and goes.
//!
//! The whole list is a request of its own, for when somebody needs it: before
//! an encrypted message goes out, as it decides who gets the room key
//! ([`Lists::complete`]), and when somebody reads it ([`Lists::read`]).
//! Readers do not wait for long. They go on with what is here, and the next
//! sync tells them that the list has come
//! ([`usir_types::matrix::SyncItem::Members`]). One that waits for news ends
//! with that ([`Lists::news`]). In the same way they get the list of a room
//! that the account has just come to, after the sync that brings the room.
//!
//! A room can come as a new one twice: when the app ended before anybody had
//! stored the first sync that brought it, and when the account's server had
//! lost the room for a while. Who came or went in between, no sync says.
//! Whoever has read the list gets it once more ([`Lists::come_anew`]).
//!
//! The server may have written the list before a sync that this device has
//! taken in when the list comes. The SDK would store it over what the sync
//! said, and nobody would ever correct that: whoever has just left would be
//! back, and get the next room keys. [`Told`] sees to it that the sync has
//! the last word.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{error, fmt};

use futures::future::{RemoteHandle, Shared};
use futures::{FutureExt, TryFutureExt};
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState;
use matrix_sdk::ruma::events::{AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use matrix_sdk_base::store::DynStateStore;
use matrix_sdk_base::{RoomInfo, RoomMembersUpdate, StateChanges, StoreError};
use serde_json::Value;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::watch;
use usir_types::clock::timeout;
use usir_types::{Clock, Result, Timestamp, UsirError};

use crate::error::sdk;
use crate::key_rules::active_members;

/// How long somebody who reads a list waits for the server.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long nobody but a sender asks again after a request that has failed,
/// from when it was made. After each one that fails as well it is twice as
/// long, up to [`LONGEST_PAUSE`].
const PAUSE: Duration = Duration::from_secs(30);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

/// Whom somebody wants to read about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    /// Those who are in the room or invited to it.
    There,
    /// Also those who have left or are banned.
    Everybody,
}

/// The lists of the rooms that this device has asked for.
pub(crate) struct Lists {
    /// The SDK's store without its wrapper.
    store: Arc<DynStateStore>,
    told: Arc<Told>,
    clock: Option<Arc<dyn Clock>>,
    rooms: Mutex<BTreeMap<OwnedRoomId, List>>,
    /// Whether a list has come since the last [`Self::replaced`].
    has_come: watch::Sender<bool>,
}

struct List {
    /// What the SDK says of it since the last [`Lists::replaced`].
    updates: Receiver<RoomMembersUpdate>,
    last: Option<Request>,
    /// Somebody has gone on without the whole list, and there is no request
    /// for it since.
    is_missed: bool,
    /// Somebody has read it since the app was opened, and goes by it and by
    /// what the syncs tell.
    is_read: bool,
}

/// A request for the whole list, for all who wait for it. It ends when nobody
/// has this any more.
#[derive(Clone)]
struct Request {
    answer: Shared<RemoteHandle<Result<()>>>,
    made_at: Timestamp,
    /// For how long this one counts when it fails.
    pause: Duration,
}

impl Request {
    /// What came of it, if it is over.
    fn outcome(&self) -> Option<Result<()>> {
        self.answer.clone().now_or_never()
    }

    fn has_failed(&self) -> bool {
        matches!(self.outcome(), Some(Err(_)))
    }
}

impl Lists {
    pub(crate) fn new(store: Arc<DynStateStore>, told: Arc<Told>, clock: Option<Arc<dyn Clock>>) -> Self {
        Self {
            store,
            told,
            clock,
            rooms: Mutex::default(),
            has_come: watch::Sender::default(),
        }
    }

    fn rooms(&self) -> MutexGuard<'_, BTreeMap<OwnedRoomId, List>> {
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, room: &Room, look: impl FnOnce(&mut List) -> T) -> T {
        let mut rooms = self.rooms();
        let list = rooms.entry(room.room_id().to_owned()).or_insert_with(|| List {
            updates: room.room_member_updates_sender.subscribe(),
            last: None,
            is_missed: false,
            is_read: false,
        });
        look(list)
    }

    /// From now on [`Self::replaced`] tells when the list of `room` was
    /// replaced, also when the SDK does so by itself.
    pub(crate) fn watch(&self, room: &Room) {
        self.with(room, |_| ());
    }

    /// Waits until a list that somebody asked for has come since the last
    /// [`Self::replaced`].
    pub(crate) async fn news(&self) {
        let mut has_come = self.has_come.subscribe();
        // The sender is here.
        let _ = has_come.wait_for(|has_come| *has_come).await;
    }

    /// The rooms whose list was replaced since the last call.
    pub(crate) fn replaced(&self) -> Vec<OwnedRoomId> {
        self.has_come.send_replace(false);
        let mut rooms = self.rooms();
        let rooms = rooms.iter_mut();
        rooms
            .filter_map(|(room, list)| is_replaced(&mut list.updates).then(|| room.clone()))
            .collect()
    }

    /// Whether this device knows everybody of `who` in `room`, which the
    /// account is in.
    pub(crate) async fn has(&self, room: &Room, who: Who) -> Result<bool> {
        if room.are_members_synced() {
            return Ok(true);
        }
        // The SDK gives up on a list more often than the syncs do: they tell
        // of every change also when they leave out messages.
        match (self.note(room).await?, who) {
            (Some(Note::Whole), _) | (None, Who::There) => {}
            (Some(Note::Old), _) | (None, Who::Everybody) => return Ok(false),
        }
        let here = active_members(&self.store, room.room_id()).await.map_err(unreadable)?;
        // As many as the server says there are. It has not said it yet of a
        // room that the account has only just joined.
        let there = room.active_members_count();
        Ok(there > 0 && here.len() as u64 == there)
    }

    /// Whether what this device has of another account in `room`, which its
    /// own is in, is how things are there; `is_here` says whether it has
    /// anything.
    pub(crate) async fn vouches(&self, room: &Room, is_here: bool) -> Result<bool> {
        if is_here && !room.are_members_synced() {
            return Ok(self.note(room).await? != Some(Note::Old));
        }
        self.has(room, Who::Everybody).await
    }

    async fn note(&self, room: &Room) -> Result<Option<Note>> {
        let note = Note::read(&self.store, room.room_id()).await;
        note.map_err(unreadable)
    }

    /// Asks the server for all members of `room`, unless the SDK takes its
    /// list for whole.
    pub(crate) async fn complete(&self, room: &Room) -> Result<()> {
        self.watch(room);
        if room.are_members_synced() {
            return Ok(());
        }
        self.request(room, |_| true).answer.await
    }

    /// Has the list of `room`, which the account is in, tell everybody of
    /// `who`. Asks the server when somebody is missing, and does not wait for
    /// long. After an error the list can still come, without another call.
    pub(crate) async fn read(&self, room: &Room, who: Who) -> Result<()> {
        if !is_brought(room) {
            if who == Who::Everybody {
                self.miss(room);
            }
            return Ok(());
        }
        self.with(room, |list| list.is_read = true);
        if self.has(room, who).await? {
            return Ok(());
        }
        let request = self.request(room, |last| self.is_over(last));
        let Some(clock) = &self.clock else {
            return request.answer.await;
        };
        let waited = clock.now().saturating_duration_since(request.made_at);
        timeout(&**clock, PATIENCE.saturating_sub(waited), request.answer).await?
    }

    /// Somebody has gone on without the whole list of `room`: after the next
    /// sync, or after the one that brings the room, the server is asked for it.
    pub(crate) fn miss(&self, room: &Room) {
        self.with(room, |list| {
            // Another one is on its way, or due after a pause.
            let is_asked = list.last.as_ref().is_some_and(|last| last.outcome() != Some(Ok(())));
            list.is_missed |= !is_asked;
        });
    }

    /// A sync has brought `room` as one that is new to the device.
    pub(crate) fn come_anew(&self, room: &str) {
        let mut rooms = self.rooms();
        if let Some((_, list)) = rooms.iter_mut().find(|(here, _)| here.as_str() == room) {
            list.is_missed |= list.is_read;
        }
    }

    /// Asks for the lists that somebody has gone on without, now that a sync
    /// has shown that the server is there.
    pub(crate) fn catch_up(&self, client: &Client) {
        let mut needed = Vec::new();
        for (room, list) in self.rooms().iter_mut() {
            let room = client.get_room(room);
            let Some(room) = room.filter(|room| room.state() == RoomState::Joined) else {
                list.is_missed = false;
                continue;
            };
            let last = list.last.as_ref();
            let is_due = last.is_some_and(|last| last.has_failed() && self.is_over(last));
            if (list.is_missed || is_due) && is_brought(&room) {
                list.is_missed = false;
                needed.extend((!room.are_members_synced()).then_some(room));
            }
        }
        for room in needed {
            self.request(&room, |last| self.is_over(last));
        }
    }

    /// Ends the requests that nobody waits for. The app may be about to sleep,
    /// or to change to another network.
    pub(crate) fn give_up(&self) {
        for list in self.rooms().values_mut() {
            if list.last.take_if(|last| last.outcome().is_none()).is_some() {
                list.is_missed = true;
            }
        }
    }

    /// While this is there, the SDK can ask for the list of `room` itself.
    pub(crate) fn asking(&self, room: &Room) -> Asking {
        self.told.asking(room.room_id(), !room.is_state_fully_synced())
    }

    /// As for all of the client: without a clock no time passes.
    fn now(&self) -> Timestamp {
        let clock = self.clock.as_ref();
        clock.map_or(Timestamp::UNIX_EPOCH, |clock| clock.now())
    }

    /// Whether the pause after `request`, which has failed, is over. Without a
    /// clock there is none.
    fn is_over(&self, request: &Request) -> bool {
        let Some(clock) = &self.clock else {
            return true;
        };
        let age = clock.now().checked_duration_since(request.made_at);
        age.is_none_or(|age| age >= request.pause)
    }

    /// The request for the list of `room` that is on its way, or a new one. It
    /// goes on when whoever waits for it gives up: over a slow network nobody
    /// would get the list otherwise. After one that has failed there is a new
    /// one if it `is_over`. Its answer can come at any moment, so whoever looks
    /// at it before asking here can be too late.
    fn request(&self, room: &Room, is_over: impl FnOnce(&Request) -> bool) -> Request {
        let made_at = self.now();
        self.with(room, |list| {
            list.is_missed = false;
            let pause = match list.last.as_ref().map(|last| (last, last.outcome())) {
                Some((last, None)) => return last.clone(),
                Some((last, Some(Err(_)))) if !is_over(last) => return last.clone(),
                Some((last, Some(Err(_)))) => LONGEST_PAUSE.min(last.pause * 2),
                Some((_, Some(Ok(())))) | None => PAUSE,
            };
            let has_come = self.has_come.clone();
            let asks = ask(room.clone(), Arc::clone(&self.told));
            let asks = asks.inspect_ok(move |()| _ = has_come.send_replace(true));
            let (task, answer) = asks.remote_handle();
            tokio::spawn(task);
            let answer = answer.shared();
            list.last.insert(Request { answer, made_at, pause }).clone()
        })
    }
}

/// Whether a sync has brought `room` since the account came there. Until then
/// this device has nothing of it, or what it had of an earlier stay.
pub(crate) fn is_brought(room: &Room) -> bool {
    room.state() == RoomState::Joined && room.is_state_fully_synced()
}

/// Has the SDK ask for all members of `room` and take them in.
async fn ask(room: Room, told: Arc<Told>) -> Result<()> {
    loop {
        let asking = told.asking(room.room_id(), !room.is_state_fully_synced());
        let answer = room.sync_members().await;
        if !asking.is_void() {
            return answer.map_err(|e| sdk("read members", e));
        }
    }
}

fn unreadable(e: StoreError) -> UsirError {
    UsirError::internal(format!("read members: {e}"))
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

/// What the syncs tell of members while there are requests for whole lists.
/// All that the SDK stores goes through [`Self::save`].
#[derive(Default)]
pub(crate) struct Told {
    /// The requests that are on their way, the first one first.
    requests: Mutex<Vec<Asked>>,
}

/// A request for a whole list.
struct Asked {
    /// Each has its own.
    number: u64,
    room: OwnedRoomId,
    /// No sync had brought the room yet since the account came there.
    is_early: bool,
    /// The accounts that syncs have told of since.
    told: BTreeSet<String>,
    /// The account of this device was among them, and may have left the room
    /// and come back. Who else did meanwhile, no sync says.
    is_void: bool,
}

impl Told {
    fn requests(&self) -> MutexGuard<'_, Vec<Asked>> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn asking(self: &Arc<Self>, room: &RoomId, is_early: bool) -> Asking {
        let mut requests = self.requests();
        let number = requests.last().map_or(0, |last| last.number + 1);
        requests.push(Asked {
            number,
            room: room.to_owned(),
            is_early,
            told: BTreeSet::new(),
            is_void: false,
        });
        Asking {
            told: Arc::clone(self),
            number,
        }
    }

    /// Saves in `store` what the SDK of the account `own_user` wants to have
    /// saved there. It wants one thing after the other.
    pub(crate) async fn save(
        &self,
        store: &DynStateStore,
        changes: &StateChanges,
        own_user: Option<&UserId>,
    ) -> Result<(), StoreError> {
        // Only a sync has a token.
        if changes.sync_token.is_some() {
            self.hear(store, changes, own_user).await?;
            return store.save_changes(changes).await;
        }
        let changes = self.sift(changes)?;
        store.save_changes(&changes).await?;
        for (room, _) in lists_in(&changes) {
            if changes.room_infos.get(room).is_some_and(RoomInfo::are_members_synced) {
                // Without this the list comes once more.
                let _ = self.note_of_list(room).write(store, room).await;
            }
        }
        Ok(())
    }

    /// The note for the whole list of `room` that has just come.
    fn note_of_list(&self, room: &RoomId) -> Note {
        let requests = self.requests();
        let asked = requests.iter().find(|asked| asked.room == *room);
        // Of a room that is new to the device a sync does not tell who has
        // been removed since the list.
        if asked.is_some_and(|asked| asked.is_early) {
            Note::Old
        } else {
            Note::Whole
        }
    }

    /// Takes in what the sync `changes` tells.
    async fn hear(
        &self,
        store: &DynStateStore,
        changes: &StateChanges,
        own_user: Option<&UserId>,
    ) -> Result<(), StoreError> {
        let mut came_anew = BTreeSet::new();
        for (room, members) in lists_in(changes) {
            let own = own_user.and_then(|own_user| members.get_key_value(own_user.as_str()));
            let Some((own_user, now)) = own else {
                continue;
            };
            let before = store.get_state_event(room, MEMBERS, own_user).await?;
            if is_new(changes, room) || !stayed(before.as_ref(), now) {
                // With an invitation the SDK drops what it had of the room.
                match before {
                    Some(RawAnySyncOrStrippedState::Sync(_)) => Note::Old.write(store, room).await?,
                    _ => Note::remove(store, room).await?,
                }
                came_anew.insert(room);
            }
        }
        let mut requests = self.requests();
        for (room, members) in lists_in(changes) {
            for asked in requests.iter_mut().filter(|asked| asked.room == *room) {
                asked.is_void |= came_anew.contains(room);
                asked.told.extend(members.keys().cloned());
            }
        }
        Ok(())
    }

    /// What is to be saved of `changes`, which are not from a sync: of a whole
    /// list the members of whom no sync has told since somebody asked for it.
    /// Fails when the list is worth nothing any more.
    fn sift<'a>(&self, changes: &'a StateChanges) -> Result<Cow<'a, StateChanges>, StoreError> {
        let requests = self.requests();
        let mut sifted = Cow::Borrowed(changes);
        for (room, _) in lists_in(changes) {
            // The SDK gives one answer to all who ask at the same time, and
            // the first one has heard the most since.
            let Some(asked) = requests.iter().find(|asked| asked.room == *room) else {
                continue;
            };
            if asked.is_void {
                return Err(StoreError::backend(Outdated));
            }
            if asked.told.is_empty() {
                continue;
            }
            let state = sifted.to_mut().state.get_mut(room);
            if let Some(members) = state.and_then(|state| state.get_mut(&MEMBERS)) {
                members.retain(|user, _| !asked.told.contains(user));
            }
        }
        Ok(sifted)
    }
}

/// What the store notes about its list of a room. Without a note it is of
/// those that the syncs have told of since the account came to the room for
/// the first time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    /// The whole list has come since the account came to the room, and the
    /// syncs have told of every change of it.
    Whole,
    /// It is from before the first sync since the account came to the room, or
    /// from an earlier stay there. Whoever has left since can still be in it.
    Old,
}

impl Note {
    fn key(room: &RoomId) -> Vec<u8> {
        format!("usir.member_list.{room}").into_bytes()
    }

    async fn read(store: &DynStateStore, room: &RoomId) -> Result<Option<Self>, StoreError> {
        let note = store.get_custom_value(&Self::key(room)).await?;
        Ok(note.map(|note| match &*note {
            b"whole" => Self::Whole,
            _ => Self::Old,
        }))
    }

    async fn write(self, store: &DynStateStore, room: &RoomId) -> Result<(), StoreError> {
        let note = match self {
            Self::Whole => &b"whole"[..],
            Self::Old => b"old",
        };
        store.set_custom_value_no_read(&Self::key(room), note.to_vec()).await
    }

    async fn remove(store: &DynStateStore, room: &RoomId) -> Result<(), StoreError> {
        store.remove_custom_value(&Self::key(room)).await?;
        Ok(())
    }
}

/// Whether the sync `changes` brings `room` as one that is new to the device:
/// only then the creation of the room comes with it. That is also so when the
/// account's server had lost the room, after it went back to a backup, and has
/// it again. For everybody else the account was there all the time.
fn is_new(changes: &StateChanges, room: &RoomId) -> bool {
    let state = changes.state.get(room);
    state.is_some_and(|state| state.contains_key(&StateEventType::RoomCreate))
}

/// Whether the account was in the room all the time between its member events
/// `before` and `now`. It has a new one also with a new name.
fn stayed(before: Option<&RawAnySyncOrStrippedState>, now: &Raw<AnySyncStateEvent>) -> bool {
    let Some(RawAnySyncOrStrippedState::Sync(before)) = before else {
        return false;
    };
    let is_in = |event: &Raw<AnySyncStateEvent>| {
        let content = event.get_field::<Value>("content").ok().flatten();
        content.is_some_and(|content| content["membership"] == "join")
    };
    let id = |event: &Raw<AnySyncStateEvent>| event.get_field::<String>("event_id").ok().flatten();
    let unsigned = now.get_field::<Value>("unsigned").ok().flatten().unwrap_or_default();
    let replaced = unsigned["replaces_state"].as_str();
    let before_id = id(before);
    before_id.is_some() && (id(now) == before_id || replaced == before_id.as_deref()) && is_in(before) && is_in(now)
}

const MEMBERS: StateEventType = StateEventType::RoomMember;

/// Member events by the account.
type Members = BTreeMap<String, Raw<AnySyncStateEvent>>;

/// The rooms in `changes` that have member events there, with those.
fn lists_in(changes: &StateChanges) -> impl Iterator<Item = (&OwnedRoomId, &Members)> {
    let rooms = changes.state.iter();
    rooms.filter_map(|(room, state)| Some((room, state.get(&MEMBERS)?)))
}

/// Why a whole list was not stored.
#[derive(Debug)]
struct Outdated;

impl fmt::Display for Outdated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the list of members is from before the account came back")
    }
}

impl error::Error for Outdated {}

/// Somebody asks for the whole list of a room for as long as this is there.
pub(crate) struct Asking {
    told: Arc<Told>,
    number: u64,
}

impl Asking {
    /// Whether the answer is worth nothing.
    fn is_void(&self) -> bool {
        let requests = self.told.requests();
        requests
            .iter()
            .any(|asked| asked.number == self.number && asked.is_void)
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.told.requests().retain(|asked| asked.number != self.number);
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{room_id, user_id};
    use matrix_sdk_base::store::{IntoStateStore, MemoryStore};
    use serde_json::json;
    use tokio::sync::broadcast::channel;
    use usir_testkit::block_on;

    use super::*;

    const BOB: &str = "@bob:example.org";
    const CAROL: &str = "@carol:example.org";
    const DAVE: &str = "@dave:example.org";
    const ME: &str = "@me:example.org";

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

    fn room() -> &'static RoomId {
        room_id!("!room:example.org")
    }

    fn me() -> &'static UserId {
        user_id!("@me:example.org")
    }

    /// The event `id` that says that `user` is in the room.
    fn is_in(user: &str, id: &str) -> Value {
        json!({ "type": "m.room.member", "state_key": user, "event_id": id, "content": { "membership": "join" } })
    }

    /// The whole list of `room`, as the server answers with it.
    fn whole_list(room: &RoomId, members: &[&str]) -> StateChanges {
        let members = members.iter().map(|user| is_in(user, "$list"));
        let mut changes = of_members(room, members.collect());
        let mut info = RoomInfo::new(room, RoomState::Joined);
        info.mark_members_synced();
        changes.add_room(info);
        changes
    }

    fn of_members(room: &RoomId, events: Vec<Value>) -> StateChanges {
        let by_user = |event: Value| {
            let user = event["state_key"].as_str().unwrap().to_owned();
            (user, Raw::new(&event).unwrap().cast_unchecked())
        };
        let mut changes = StateChanges::default();
        let state = changes.state.entry(room.to_owned()).or_default();
        state.insert(MEMBERS, events.into_iter().map(by_user).collect());
        changes
    }

    /// What a sync says of the members of `room`.
    fn news(room: &RoomId, events: Vec<Value>) -> StateChanges {
        let mut changes = of_members(room, events);
        changes.sync_token = Some("token".to_owned());
        changes
    }

    /// A device of [`ME`] with its store.
    struct Device {
        told: Arc<Told>,
        store: Arc<DynStateStore>,
    }

    impl Device {
        fn new() -> Self {
            Self {
                told: Arc::default(),
                store: MemoryStore::new().into_state_store(),
            }
        }

        /// The SDK saves `changes`. Whose member events of `room` in the store
        /// are the ones in there, or `None` when it fails.
        async fn saves(&self, changes: &StateChanges, room: &RoomId) -> Option<Vec<String>> {
            self.told.save(&self.store, changes, Some(me())).await.ok()?;
            let mut taken = Vec::new();
            for (user, event) in &changes.state[room][&MEMBERS] {
                let there = self.store.get_state_event(room, MEMBERS, user).await.unwrap();
                let Some(RawAnySyncOrStrippedState::Sync(there)) = there else {
                    continue;
                };
                if there.json().get() == event.json().get() {
                    taken.push(user.clone());
                }
            }
            Some(taken)
        }

        async fn note(&self, room: &RoomId) -> Option<Note> {
            Note::read(&self.store, room).await.unwrap()
        }
    }

    #[test]
    fn what_a_sync_says_stands_against_an_older_list() {
        block_on(async {
            let device = Device::new();
            let other = room_id!("!other:example.org");
            let list = whole_list(room(), &[BOB, CAROL]);
            let says = |room: &RoomId, id: &str, users: &[&str]| {
                news(room, users.iter().map(|user| is_in(user, id)).collect())
            };

            // From before somebody asked: the list is newer.
            assert_eq!(device.saves(&says(room(), "$1", &[BOB]), room()).await.unwrap(), [BOB]);
            let asking = device.told.asking(room(), false);
            assert_eq!(device.saves(&list, room()).await.unwrap(), [BOB, CAROL]);

            // Another room says nothing about this one, and a sync is stored
            // as it is.
            assert_eq!(
                device.saves(&says(other, "$2", &[CAROL]), other).await.unwrap(),
                [CAROL]
            );
            assert_eq!(device.saves(&list, room()).await.unwrap(), [BOB, CAROL]);
            for id in ["$3", "$4"] {
                let news = says(room(), id, &[BOB, DAVE]);
                assert_eq!(device.saves(&news, room()).await.unwrap(), [BOB, DAVE]);
            }
            // The answer is the one to the first who asked.
            let later = device.told.asking(room(), false);
            assert_eq!(device.saves(&list, room()).await.unwrap(), [CAROL]);
            let list_of_other = whole_list(other, &[BOB, CAROL]);
            assert_eq!(device.saves(&list_of_other, other).await.unwrap(), [BOB, CAROL]);

            drop(asking);
            assert_eq!(device.saves(&list, room()).await.unwrap(), [BOB, CAROL]);
            assert!(!later.is_void());
            drop(later);
            assert!(device.told.requests().is_empty());
        });
    }

    /// Who came and went while the account was not there, no sync says.
    #[test]
    fn a_list_from_before_the_account_came_back_is_worth_nothing() {
        block_on(async {
            let device = Device::new();
            let list = whole_list(room(), &[BOB]);
            let joined = device.saves(&news(room(), vec![is_in(ME, "$1")]), room()).await;
            assert!(joined.is_some());
            assert_eq!(device.note(room()).await, None);
            let asking = device.told.asking(room(), false);
            assert!(device.saves(&list, room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Whole));

            // The same event once more, and a new name.
            let mut renamed = is_in(ME, "$2");
            renamed["unsigned"] = json!({ "replaces_state": "$1" });
            for own in [is_in(ME, "$1"), renamed] {
                assert!(device.saves(&news(room(), vec![own]), room()).await.is_some());
                assert!(!asking.is_void());
                assert_eq!(device.note(room()).await, Some(Note::Whole));
            }

            // What this one replaces is not here.
            let mut back = is_in(ME, "$4");
            back["unsigned"] = json!({ "replaces_state": "$3" });
            assert!(device.saves(&news(room(), vec![back]), room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Old));
            assert_eq!(device.saves(&list, room()).await, None);
            assert!(asking.is_void());
            // For whoever asks from now on it could still be that answer.
            let again = device.told.asking(room(), false);
            assert_eq!(device.saves(&list, room()).await, None);
            drop(asking);
            assert!(!again.is_void());
            assert_eq!(device.note(room()).await, Some(Note::Old));
            assert!(device.saves(&list, room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Whole));
        });
    }

    /// Nobody in the room knows of it, and the account has joined once more as
    /// if it had changed its name.
    #[test]
    fn a_list_from_before_the_server_lost_the_room_is_worth_nothing() {
        block_on(async {
            let device = Device::new();
            let created = |mut changes: StateChanges| {
                let event = json!({ "type": "m.room.create", "state_key": "", "event_id": "$0", "content": {} });
                let state = changes.state.get_mut(room()).unwrap();
                let created = Raw::new(&event).unwrap().cast_unchecked();
                state.insert(StateEventType::RoomCreate, [(String::new(), created)].into());
                changes
            };
            let list = whole_list(room(), &[ME, BOB]);
            let first = created(news(room(), vec![is_in(ME, "$1")]));
            assert!(device.saves(&first, room()).await.is_some());
            assert_eq!(device.note(room()).await, None);
            assert!(device.saves(&list, room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Whole));

            let asking = device.told.asking(room(), false);
            let mut back = is_in(ME, "$2");
            back["unsigned"] = json!({ "replaces_state": "$list" });
            assert!(device.saves(&created(news(room(), vec![back])), room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Old));
            assert!(asking.is_void());
        });
    }

    #[test]
    fn only_who_was_in_the_room_stayed_there() {
        let raw = |event: &Value| -> Raw<AnySyncStateEvent> { Raw::new(event).unwrap().cast_unchecked() };
        let out = |id: &str| {
            let mut event = is_in(ME, id);
            event["content"]["membership"] = json!("leave");
            event
        };
        let after = |mut event: Value, replaced: &str| {
            event["unsigned"] = json!({ "replaces_state": replaced });
            event
        };
        let stayed = |before: &Value, now: &Value| {
            let before = RawAnySyncOrStrippedState::Sync(raw(before));
            stayed(Some(&before), &raw(now))
        };
        let first = is_in(ME, "$1");
        assert!(stayed(&first, &first));
        assert!(stayed(&first, &after(is_in(ME, "$2"), "$1")));
        assert!(!stayed(&first, &is_in(ME, "$2")));
        assert!(!stayed(&first, &after(is_in(ME, "$3"), "$2")));
        assert!(!stayed(&first, &after(out("$2"), "$1")));
        assert!(!stayed(&out("$1"), &after(is_in(ME, "$2"), "$1")));
        assert!(!stayed(
            &json!({ "content": { "membership": "join" } }),
            &is_in(ME, "$2")
        ));
        assert!(!super::stayed(None, &raw(&first)));
    }

    /// The first sync that brings the room tells of those who write what it
    /// brings, not of whoever was removed just before.
    #[test]
    fn a_list_from_before_the_first_sync_is_not_whole_for_long() {
        block_on(async {
            let device = Device::new();
            let list = whole_list(room(), &[ME, BOB]);
            let early = device.told.asking(room(), true);
            assert!(device.saves(&list, room()).await.is_some());
            drop(early);
            assert_eq!(device.note(room()).await, Some(Note::Old));
            assert!(
                device
                    .saves(&news(room(), vec![is_in(ME, "$list")]), room())
                    .await
                    .is_some()
            );
            assert_eq!(device.note(room()).await, Some(Note::Old));

            let _asking = device.told.asking(room(), false);
            assert!(device.saves(&list, room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Whole));
        });
    }

    /// Only the answer to whoever asked for all members is the whole list.
    #[test]
    fn some_members_are_no_list() {
        block_on(async {
            let device = Device::new();
            let some = of_members(room(), vec![is_in(ME, "$1"), is_in(BOB, "$1")]);
            assert!(device.saves(&some, room()).await.is_some());
            assert_eq!(device.note(room()).await, None);
            assert!(device.saves(&whole_list(room(), &[ME, BOB]), room()).await.is_some());
            assert_eq!(device.note(room()).await, Some(Note::Whole));
        });
    }
}
