// SPDX-License-Identifier: AGPL-3.0-only

//! Chats that the user had before this phone, and that it has nothing of.
//!
//! The first sync of a new phone brings every room that the account is in,
//! and the rooms of direct chats are marked. In the account data of each this
//! account keeps a sealed record of who the peer is and which identity it
//! had. What this phone can open of that is its own word. Without a record it
//! is up to the server who is in the room, so the user confirms the peer
//! first, or says who it is when several accounts can be.
//!
//! In a room that another account created only that one can be the peer: the
//! ID of the room proves who did, and whoever accepted its request knew it by
//! its account. Of a room of this account the server can hide whom it
//! invited, and add others.
//!
//! A phone that has had its first sync takes in such a room only by a
//! record. That is for a chat which the phone before this one started or
//! accepted until the user was through with the move. A server that says
//! that this account joined some room proves nothing. While this phone has no
//! key for the record, it only remembers the room.

use std::collections::BTreeSet;
use std::time::Duration;

use futures::FutureExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use usir_types::archive::{ConversationKind, ConversationRecord};
use usir_types::matrix::{RoomEvent, TimelineGap};
use usir_types::{ConversationId, DeviceId, ErrorKind, Result, RoomId, Timestamp, UserId, UsirError, identity};

use super::Reply;
use super::ignoring::IgnoreList;
use super::jobs::{Done, Finding, FoundChat, OnServer, Outcome, unavailable};
use super::state::{Answer, Core, Entry, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Chat, ChatState, Past, Registration, Standing, candidates, nobody, state_by, wrong_state};
use crate::events::{MARKER, PeerRecord};

/// How long this phone waits before it looks again into a room that may be
/// the one of a chat which the user starts right now.
const ONE_MOMENT: Duration = Duration::from_secs(5);
/// How often a start makes sure that the records are still sealed with the
/// record key of the account.
const COMPARE_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);

/// A room that may be a chat which this phone has nothing of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FoundRoom {
    pub room_id: RoomId,
    /// The account was in it before this phone was there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    from_before: bool,
    /// When the last thing happened in it that a sync brought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<Timestamp>,
    /// The other accounts that are or were in it: the user may have known
    /// their identities. `None` until this phone has heard which: then it can
    /// be anybody.
    #[serde(skip)]
    pub accounts: Option<BTreeSet<UserId>>,
    /// The archive has something else.
    #[serde(skip)]
    is_changed: bool,
}

impl Entry for FoundRoom {
    const PREFIX: &'static str = "found/";

    fn suffix(&self) -> String {
        self.room_id.to_string()
    }
}

/// This phone, as one of the account's devices, since the first start of the
/// app with the login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ThisDevice {
    pub device: DeviceId,
    /// The first sync is over.
    pub has_synced: bool,
    #[serde(default)]
    pub ignoring: IgnoreList,
}

impl Entry for ThisDevice {
    const PREFIX: &'static str = "device";

    fn suffix(&self) -> String {
        String::new()
    }
}

/// The record key that the peer records are sealed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RecordKey {
    /// The number that names it in what it sealed.
    pub kid: String,
    /// When this phone last found that it is the account's.
    pub found: Timestamp,
}

impl Entry for RecordKey {
    const PREFIX: &'static str = "record_key";

    fn suffix(&self) -> String {
        String::new()
    }
}

/// Whether an archive has nothing but the room of a direct chat: a backup
/// from before the account replaced its key does not say whose a chat is.
pub(super) fn is_bare(record: &ConversationRecord) -> bool {
    record.kind == ConversationKind::Direct && record.data == json!({})
}

impl Core {
    // --- Finding the rooms -------------------------------------------------

    /// Reads back what this phone found and what it sealed.
    pub async fn load_found(&mut self, conversations: &[ConversationRecord]) -> Result<()> {
        let last = self.read::<ThisDevice>().await?.pop();
        let this = last.as_ref().filter(|last| last.device == self.device);
        self.awaits_first_sync = this.is_none_or(|this| !this.has_synced);
        self.ignoring = this.map(|this| this.ignoring.clone()).unwrap_or_default();
        if this.is_none() {
            self.unsaved.insert(Kept::Device);
        }
        if last.is_some_and(|last| last.device != self.device) {
            // The account may have been on another phone since the archive got
            // its last message.
            let now = self.server_now();
            for (id, chat) in &mut self.chats {
                chat.past = Some(Past::before(now));
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
        }
        for found in self.read::<FoundRoom>().await? {
            self.found.insert(found.room_id.clone(), found);
        }
        for bare in conversations.iter().filter(|record| is_bare(record)) {
            if let Some(room) = &bare.room_id {
                let found = self.find(room, true);
                found.at = found.at.max(Some(bare.last_activity));
            }
        }
        for room in keys_where(&self.found, |found| self.knows(&found.room_id)) {
            self.forget_found(&room);
        }
        if !self.awaits_first_sync {
            self.note_accounts().await;
        }
        // The app may have ended before the engine heard of another one. To
        // ask the server for it once a day is enough.
        let kept = self.deps.identity.record_key_id().await.ok().flatten();
        let is_kept = |known: &&RecordKey| kept.as_ref().is_none_or(|kept| *kept == known.kid);
        let compared = self.record_key.as_ref().filter(is_kept).map(|key| key.found);
        let due = match compared.filter(|_| self.waiting_for_records().is_empty()) {
            Some(compared) => compared.saturating_add(COMPARE_AGAIN),
            None => self.now(),
        };
        self.tasks.schedule(Task::FindRecordKey, due);
        Ok(())
    }

    fn find(&mut self, room: &RoomId, from_before: bool) -> &mut FoundRoom {
        self.found.entry(room.clone()).or_insert_with(|| FoundRoom {
            room_id: room.clone(),
            from_before,
            at: None,
            accounts: None,
            is_changed: true,
        })
    }

    pub fn forget_found(&mut self, room: &RoomId) {
        if self.found.remove(room).is_some() {
            self.tasks.cancel(&Task::LookInto(room.clone()));
            self.unsaved.insert(Kept::Found(room.clone()));
        }
    }

    /// Whether `event` shows a chat that this phone has nothing of, or
    /// happened in the room of one.
    pub fn is_of_found(&self, event: &RoomEvent) -> bool {
        self.found.contains_key(&event.room_id) || (self.awaits_first_sync && is_marker(event))
    }

    /// A sync brought `event`, and with `in_timeline` it is one of the latest
    /// of its room.
    pub fn on_event_of_found(&mut self, event: &RoomEvent, in_timeline: bool) {
        if self.knows(&event.room_id) || !self.is_of_found(event) {
            return;
        }
        let at = self.time_of(event.origin_server_ts);
        let found = self.find(&event.room_id, true);
        if in_timeline && found.at < Some(at) {
            (found.at, found.is_changed) = (Some(at), true);
        }
    }

    /// The account data of `room` has a peer record now.
    pub fn on_peer_record(&mut self, room: &RoomId) {
        let id = Chat::id_of(room);
        match self.chats.get(&id) {
            Some(chat) if self.reads_records && chat.waits_for_record() => {
                self.tasks.schedule(Task::ReadRecord(id), self.now());
            }
            None if !self.knows(room) => drop(self.find(room, self.awaits_first_sync)),
            _ => {}
        }
    }

    /// A sync is over. The first one of a device brings every room that the
    /// account is in.
    ///
    /// Nothing of what it found is in the archive before: when the app ends in
    /// between, the gateway gives this phone again what the sync brought.
    pub async fn place_found(&mut self) {
        let was_first = std::mem::take(&mut self.awaits_first_sync);
        if was_first {
            self.unsaved.insert(Kept::Device);
        }
        for (room, found) in &mut self.found {
            if std::mem::take(&mut found.is_changed) {
                self.unsaved.insert(Kept::Found(room.clone()));
            }
        }
        if self.note_accounts().await || was_first {
            self.read_records();
        }
        if was_first {
            // Now this phone can say whom the user may have known.
            for room in self.invites.keys().cloned().collect::<Vec<_>>() {
                self.match_halves(&room).await;
            }
        }
    }

    /// Notes who is in the rooms that are new. Gives whether there are any.
    async fn note_accounts(&mut self) -> bool {
        let mut are_there = false;
        for (room, found) in self.found.iter_mut().filter(|(_, found)| found.accounts.is_none()) {
            are_there = true;
            let members = match self.deps.matrix.members(room).await {
                Ok(members) => members,
                Err(error) if error.kind == ErrorKind::NotFound => Vec::new(),
                // The next sync asks again.
                Err(_) => continue,
            };
            let can_be = candidates(&members, &self.me).into_iter();
            found.accounts = Some(can_be.map(|account| account.user_id).collect());
        }
        are_there
    }

    // --- The record key ----------------------------------------------------

    /// The tasks that read the peer records which may say what this phone
    /// does not know.
    fn waiting_for_records(&self) -> Vec<Task> {
        let rooms = self.found.keys().cloned().map(Task::LookInto);
        let chats = keys_where(&self.chats, Chat::waits_for_record);
        rooms.chain(chats.into_iter().map(Task::ReadRecord)).collect()
    }

    /// Has those records read, once this phone has the record key of the
    /// account, or knows that there is none.
    fn read_records(&mut self) {
        let waiting = self.waiting_for_records();
        if self.awaits_first_sync || waiting.is_empty() {
            return;
        }
        let now = self.now();
        if !self.reads_records {
            return self.tasks.schedule(Task::FindRecordKey, now);
        }
        for task in waiting {
            self.tasks.ensure(task, now);
        }
    }

    /// This phone seals with the record key `kid` now, or the account has
    /// none.
    ///
    /// The peer records on the server do not open with another key than the
    /// one that sealed them. So with a new one every record is written again,
    /// from what this phone registered.
    pub fn on_record_key(&mut self, kid: Option<String>) {
        let now = self.now();
        self.reads_records = true;
        self.read_records();
        let Some(kid) = kid else {
            return;
        };
        let is_new = self.record_key.as_ref().is_none_or(|known| known.kid != kid);
        self.record_key = Some(RecordKey { kid, found: now });
        self.unsaved.insert(Kept::RecordKey);
        for (id, chat) in &mut self.chats {
            if is_new && chat.state != ChatState::Incoming {
                (chat.record_due, chat.reseal) = (true, true);
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
            if chat.record_due {
                self.tasks.schedule(Task::WriteRecord(id.clone()), now);
            }
        }
    }

    /// The server has the record of `registration`, sealed with the record
    /// key `kid`.
    pub fn record_written(&mut self, id: &ConversationId, registration: &Registration, kid: &str) {
        let now = self.now();
        if self.record_key.as_ref().is_none_or(|known| known.kid != kid) {
            // It changed on the way. All records follow.
            return self.tasks.schedule(Task::FindRecordKey, now);
        }
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.registration.as_ref() == Some(registration) {
            (chat.record_due, chat.reseal) = (false, false);
            self.unsaved.insert(Kept::Chat(id.clone()));
        } else {
            self.tasks.schedule(Task::WriteRecord(id.clone()), now);
        }
    }

    // --- What the server has -----------------------------------------------

    /// This phone looked into a room: `chat` is what is there, `None` when
    /// that is no chat.
    pub async fn looked_into(&mut self, room: &RoomId, chat: Option<FoundChat>) {
        let Some(found) = self.found.get(room).cloned() else {
            return;
        };
        let now = self.now();
        let Some(chat) = chat else {
            return self.forget_found(room);
        };
        if chat.record.is_none() && !found.from_before {
            // The user may still bring the key for the record.
            if !chat.is_sealed {
                self.forget_found(room);
            }
            return;
        }
        let is_own = chat.creator == self.me;
        if chat.record.is_none() && is_own && !self.opening.is_empty() {
            let again = now.saturating_add(ONE_MOMENT);
            return self.tasks.schedule(Task::LookInto(room.clone()), again);
        }
        let can_be = candidates(&chat.members, &self.me);
        let peer = match (&chat.record, &can_be[..]) {
            (Some(record), _) => record.peer().clone(),
            (None, _) if !is_own => chat.creator,
            // It took back its own request, for example.
            (None, []) => return self.forget_found(room),
            (None, [only]) => only.user_id.clone(),
            (None, _) => nobody(),
        };
        let is_peer = |user: &UserId| *user == peer || (peer == nobody() && *user != self.me);
        let peers = chat.members.iter().filter(|member| is_peer(&member.user_id));
        let state = state_by(peers, is_own);
        let registration = chat.record.as_ref().map(PeerRecord::registration);
        let (at, policy) = (found.at.unwrap_or(now), self.new_policy());
        let mut chat = Chat::found(room.clone(), peer.clone(), state, registration, at, policy);
        chat.past = Some(Past::before(self.server_now()));
        if !self.blocks.contains_key(&peer) {
            chat.gaps.push(TimelineGap::whole_timeline());
        }
        let id = self.add(chat).await;
        if state != ChatState::Requested {
            self.open_line(&id);
        }
        self.tell_settings(&id);
        if self.listens_to(&peer) {
            // Of an account that this phone never checked nobody could
            // confirm the identity.
            self.tasks.schedule(Task::CheckPeer(peer), now);
        }
    }

    /// What the server has as the peer record of a chat.
    pub async fn on_record(&mut self, id: &ConversationId, found: OnServer) {
        let Some(chat) = self.chats.get(id).filter(|chat| chat.waits_for_record()) else {
            return;
        };
        let record = match found {
            OnServer::Record(record) if *record.peer() != self.me => Some(*record),
            _ => None,
        };
        let Some(ours) = chat.registration.clone() else {
            let (peer, room) = (chat.peer.clone(), chat.room_id.clone());
            // Once the user has confirmed the peer, this phone writes one.
            if chat.record_unread
                && let Some(chat) = self.chats.get_mut(id)
            {
                chat.record_unread = false;
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
            if let Some(record) = record
                && (*record.peer() == peer || self.is_own_room(&room).await)
            {
                let registration = Some(record.registration());
                self.take_peer(id, record.peer().clone(), registration).await;
            }
            return;
        };
        let theirs = record.filter(|record| *record.peer() == chat.peer);
        let counts = theirs
            .iter()
            .map(PeerRecord::registration)
            .fold(ours.clone(), Registration::or);
        let is_other = counts != ours;
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        chat.record_unread = false;
        if is_other {
            chat.go_by(counts);
            self.rules_due.insert(id.clone());
        }
        chat.record_due = theirs != chat.peer_record();
        chat.reseal &= chat.record_due;
        self.unsaved.insert(Kept::Chat(id.clone()));
        if is_other {
            let peer = chat.peer.clone();
            self.fit_together_with(&peer);
            self.look_again(&peer);
        }
        self.resume(id);
    }

    async fn is_own_room(&self, room: &RoomId) -> bool {
        let creation = self.deps.matrix.room_creation(room).await;
        matches!(creation, Ok(Some(creation)) if creation.creator == self.me)
    }

    // --- Who the peer is ---------------------------------------------------

    /// The user says who the peer of a chat is.
    pub fn choose_peer(&mut self, id: ConversationId, peer: UserId, reply: Reply<()>) {
        match self.can_be_peer(&id, &peer) {
            Ok(()) => {
                let check = self.remote().check_peer(peer.clone());
                self.jobs
                    .push(check.map(|outcome| Done::Chosen(id, peer, outcome, reply)));
            }
            Err(error) => self.answers.push(Answer::Unit(reply, Err(error))),
        }
    }

    fn can_be_peer(&self, id: &ConversationId, user: &UserId) -> Result<()> {
        let chat = self.chat(id)?;
        if chat.has_peer() {
            return Err(wrong_state());
        }
        if !chat.others.iter().any(|other| other.user_id == *user) {
            return Err(UsirError::not_found("no such account in the room of the chat"));
        }
        Ok(())
    }

    /// The account that the user chose is checked, or it is not.
    pub async fn chosen(&mut self, id: ConversationId, peer: UserId, outcome: Outcome<Finding>, reply: Reply<()>) {
        let result = match (outcome.result, outcome.check) {
            (Err(error), _) => Err(error),
            (Ok(_), None) => Err(UsirError::internal("the check of the peer found nothing")),
            (Ok(_), Some(check)) if check.master_key.is_none() => Err(unavailable()),
            // The chat may have changed since.
            (Ok(_), Some(check)) => self.can_be_peer(&id, &peer).map(|()| check),
        };
        let result = match result {
            Ok(check) => {
                // Another chat may go by an identity of this account. If not,
                // the one counts that its server shows, as at the first
                // contact; one that fails its check stays out.
                let is_fine = Standing::of(&check, identity::Registration::None, false) == Standing::Proceed;
                let shown = || Registration::from_check(&check, self.now()).filter(|_| is_fine);
                let registration = self.registered(&peer).or_else(shown);
                self.take_peer(&id, peer, registration).await;
                Ok(())
            }
            Err(error) => Err(error),
        };
        self.answers.push(Answer::Unit(reply, result));
    }

    /// The peer of a chat that had no registration is `peer`, and goes by
    /// `registration` if anything is known.
    async fn take_peer(&mut self, id: &ConversationId, peer: UserId, registration: Option<Registration>) {
        let Some(room) = self.chats.get(id).map(|chat| chat.room_id.clone()) else {
            return;
        };
        let members = self.deps.matrix.members(&room).await.unwrap_or_default();
        let is_own = self.is_own_room(&room).await;
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.peer != peer {
            let peers = members.iter().filter(|member| member.user_id == peer);
            chat.stand_at(state_by(peers, is_own));
            chat.peer = peer.clone();
        }
        let has_messages = chat.state != ChatState::Requested;
        self.unsaved.insert(Kept::Chat(id.clone()));
        if has_messages {
            self.open_line(id);
        }
        if let Some(line) = self.lines.get_mut(id) {
            line.set_peer(peer.clone());
        }
        if let Some(registration) = registration {
            self.identified(id, registration);
        }
        self.fit_together_with(&peer);
        for id in self.with_peer(&peer) {
            self.apply_settings(&id);
        }
        self.recall(&peer).await;
        self.refresh(id).await;
    }
}

fn is_marker(event: &RoomEvent) -> bool {
    event.event_type == MARKER && event.state_key.as_deref() == Some("")
}
