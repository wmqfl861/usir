// SPDX-License-Identifier: AGPL-3.0-only

//! Takes the direct chats of a backup into the archive of this phone.
//!
//! The backup can be old, and this phone may know more than it does. What
//! this phone has stays, and the backup fills in what is missing. Where both
//! have something about whom messages go to, the rules are:
//!
//! - Of two registrations of a peer the one counts that the user confirmed,
//!   then the one that was seen first. So when the peer has another identity
//!   by now, the user is asked, even when the server showed it to this phone
//!   before the backup came.
//! - A message that waited in a file goes when the user says so. The old
//!   phone, face to face, hands over its messages, and they go on by
//!   themselves.
//! - A chat that this phone is leaving does not come back, and an account
//!   that the user blocked on either phone stays blocked. One that the other
//!   phone was leaving stays only if the user has gone on with it here.
//! - Of a chat that is new to this phone, all that the server has is missing
//!   ([`super::gaps`]), also what the syncs of this phone brought before the
//!   backup came. The same goes for one that this phone found on the server
//!   ([`super::found`]): the backup brings the keys for what was in it. What
//!   the peer's phone said besides, and took back, that phone says again
//!   once this one told it the settings of this side.
//!
//! The engine is not running meanwhile. Its next start brings together what
//! came in several parts, and drops what an import that ended early left
//! alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use usir_types::archive::{
    ArchiveRow, ConversationRecord, ImportSource, MessageRecord, ModuleImport, ModuleImported, Mutation, Window,
};
use usir_types::matrix::TimelineGap;
use usir_types::{Archive, Clock, ConversationId, MessageId, Moment, Result, ServerTime, Timestamp, UserId};

use super::Block;
use super::found::is_bare;
use super::incoming::{Invite, Waiting};
use super::messages::Later;
use super::peers::Known;
use super::rooms::Leaving;
use super::state::{Core, Entry, keys_where};
use crate::chat::{Chat, ChatState, Past, Place};
use crate::delivery::{Delivery, OutgoingState, OutgoingStatus, Path, RECORD_MODULE, Saved};

/// How many of the last messages say whether the user has gone on with a chat:
/// the lines between them do not count.
const LAST_FEW: usize = 20;

/// Takes in the rows of the direct chats, from a backup file and from the old
/// phone alike.
#[derive(Clone)]
pub struct BackupImport {
    archive: Arc<dyn Archive>,
    clock: Arc<dyn Clock>,
    server_time: ServerTime,
}

impl BackupImport {
    /// For the archive of the account whose backup it is. `server_time` says
    /// what time it is on the account's server.
    pub fn new(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>, server_time: ServerTime) -> Self {
        Self {
            archive,
            clock,
            server_time,
        }
    }
}

#[async_trait]
impl ModuleImport for BackupImport {
    async fn import(&self, rows: Vec<ArchiveRow>, from: ImportSource) -> Result<ModuleImported> {
        let now = Moment {
            phone: self.clock.now(),
            server: (self.server_time)(),
        };
        let mut import = Import {
            archive: &*self.archive,
            from,
            now: now.on_server(),
            records: BTreeMap::new(),
            deliveries: BTreeMap::new(),
            chats: Vec::new(),
        };
        let mut imported = ModuleImported::default();
        for row in rows {
            let is_taken = match row {
                ArchiveRow::Record { key, value, .. } => import.record(key, value).await?,
                ArchiveRow::Conversation(record) => {
                    let waiting = import.conversation(record).await?;
                    imported.unsent += waiting.unwrap_or_default();
                    waiting.is_some()
                }
                _ => false,
            };
            imported.skipped += u64::from(!is_taken);
        }
        self.archive.commit(import.into_mutations()).await?;
        Ok(imported)
    }
}

/// One call: what it writes in the end.
struct Import<'a> {
    archive: &'a dyn Archive,
    from: ImportSource,
    /// The time on the account's server: what it still has, that says.
    now: Timestamp,
    records: BTreeMap<String, Vec<u8>>,
    /// The deliveries that it has read, with what the rows added.
    deliveries: BTreeMap<ConversationId, Option<Saved>>,
    chats: Vec<ConversationRecord>,
}

impl Import<'_> {
    fn into_mutations(self) -> Vec<Mutation> {
        let deliveries = self.deliveries.into_iter().filter_map(|(chat, saved)| {
            let key = Delivery::record_key(&chat);
            Some((key, saved?.to_bytes()))
        });
        let records = self.records.into_iter().chain(deliveries);
        let records = records.map(|(key, value)| Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key,
            value: Some(value),
        });
        let chats = self.chats.into_iter().map(Mutation::PutConversation);
        records.chain(chats).collect()
    }

    /// What is under `key` now.
    async fn at(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match self.records.get(key) {
            Some(value) => Ok(Some(value.clone())),
            None => self.archive.record(RECORD_MODULE, key).await,
        }
    }

    /// The delivery of a chat, as far as there is one.
    async fn delivery_of(&mut self, chat: &ConversationId) -> Result<&mut Option<Saved>> {
        if !self.deliveries.contains_key(chat) {
            let record = self.archive.record(RECORD_MODULE, &Delivery::record_key(chat)).await?;
            let saved = record.and_then(|record| Saved::from_bytes(&record));
            self.deliveries.insert(chat.clone(), saved);
        }
        Ok(self.deliveries.entry(chat.clone()).or_default())
    }

    // --- Records -----------------------------------------------------------

    /// Takes in a record; `false` for one that this version does not know.
    async fn record(&mut self, key: String, value: Vec<u8>) -> Result<bool> {
        if let Some(chat) = Delivery::chat_of(&key) {
            return self.delivery(&chat, &value).await;
        }
        if let Some((chat, message)) = Delivery::message_of(&key) {
            return match key.rsplit_once('/') {
                Some((_, path)) if key.starts_with("in/") => {
                    let is_known = Path::named(path).is_some();
                    if is_known {
                        self.records.insert(key, Vec::new());
                    }
                    Ok(is_known)
                }
                _ => self.outgoing(key, &chat, &message, &value).await,
            };
        }
        if key.starts_with(Known::PREFIX) {
            return self.known(key, &value).await;
        }
        let leaving = entry::<Leaving>(&key, &value);
        let fits = leaving.is_some()
            || entry::<Block>(&key, &value).is_some()
            || entry::<Invite>(&key, &value).is_some()
            || entry::<Later>(&key, &value).is_some()
            || entry::<Waiting>(&key, &value).is_some();
        let is_over = match leaving {
            Some(leaving) => !self.goes_on(&leaving).await?,
            None => true,
        };
        // The server's list does not say by what name the user knew an account.
        let has_no_name = |ours: Vec<u8>| entry::<Block>(&key, &ours).is_some_and(|ours| ours.name.is_none());
        if fits && is_over && self.at(&key).await?.is_none_or(has_no_name) {
            self.records.insert(key, value);
        }
        Ok(fits)
    }

    /// Whether this phone has the chat that the other one was `leaving`, and
    /// not only because the server still had it.
    async fn goes_on(&self, leaving: &Leaving) -> Result<bool> {
        let id = Chat::id_of(&leaving.room_id);
        let Some(ours) = self.archive.conversation(&id).await? else {
            return Ok(false);
        };
        let is_found = Chat::from_record(&ours).is_some_and(|chat| chat.is_found);
        let last = self.archive.messages(&id, Window::Latest { limit: LAST_FEW }).await?;
        // Nor does what the server had of the chat.
        let is_silent = last.iter().all(|message| message.is_note() || message.is_unproven());
        Ok(!is_found || !is_silent || leaving.unanswered.is_some())
    }

    /// Whom the user goes by without a chat.
    async fn known(&mut self, key: String, value: &[u8]) -> Result<bool> {
        let Some(mut known) = entry::<Known>(&key, value) else {
            return Ok(false);
        };
        if let Some(ours) = self.at(&key).await? {
            let Some(ours) = Known::from_bytes(&ours) else {
                // From a later version of the app.
                return Ok(true);
            };
            known.registration = match (ours.registration, known.registration) {
                (Some(ours), Some(theirs)) => Some(ours.or(theirs)),
                (ours, theirs) => ours.or(theirs),
            };
        }
        self.records.insert(key, known.to_bytes());
        Ok(true)
    }

    /// What of a chat the peer had not confirmed.
    async fn delivery(&mut self, chat: &ConversationId, value: &[u8]) -> Result<bool> {
        let Some(theirs) = Saved::from_bytes(value) else {
            return Ok(false);
        };
        if self.delivery_of(chat).await?.is_none() && self.at(&Delivery::record_key(chat)).await?.is_some() {
            // From a later version of the app.
            return Ok(true);
        }
        let ours = self.delivery_of(chat).await?.take();
        let mut out_of_date = BTreeSet::new();
        for (message, is_recall) in theirs.unconfirmed() {
            if ours.as_ref().is_some_and(|ours| ours.has(message)) {
                continue;
            }
            // This phone has finished with it: the peer has it, or knows that
            // the user took it back.
            let record = self.archive.message(chat, message).await?;
            let is_taken_back = record.is_some_and(|record| record.recalled_by().is_some());
            let status = self.at(&Delivery::outgoing_key(chat, message)).await?;
            let has_arrived = status.is_some_and(|status| !is_open(&status));
            if is_taken_back || (has_arrived && !is_recall) {
                out_of_date.insert(message.clone());
            }
        }
        let (merged, statuses) = Saved::merge(ours, theirs, &out_of_date, self.from, self.now);
        for (message, status) in statuses {
            self.set_status(&Delivery::outgoing_key(chat, &message), &status);
        }
        *self.delivery_of(chat).await? = Some(merged);
        Ok(true)
    }

    /// What became of a message of this account.
    async fn outgoing(
        &mut self,
        key: String,
        chat: &ConversationId,
        message: &MessageId,
        value: &[u8],
    ) -> Result<bool> {
        let Ok(theirs) = serde_json::from_slice::<OutgoingStatus>(value) else {
            return Ok(false);
        };
        let has_arrived = theirs.state == OutgoingState::Delivered;
        if let Some(ours) = self.at(&key).await? {
            let ours = serde_json::from_slice(&ours).ok().filter(|_| has_arrived);
            let delivery = self.delivery_of(chat).await?.as_mut();
            let confirmed = delivery.zip(ours);
            if let Some(status) = confirmed.and_then(|(delivery, ours)| delivery.confirm(message, ours, theirs)) {
                self.set_status(&key, &status);
            }
            return Ok(true);
        }
        self.set_status(&key, &theirs);
        if let Some(delivery) = self.delivery_of(chat).await?.as_mut().filter(|_| !has_arrived) {
            // Taken back, or written after the backup had the delivery.
            delivery.compare_later();
        }
        Ok(true)
    }

    fn set_status(&mut self, key: &str, status: &OutgoingStatus) {
        let status = serde_json::to_vec(status).expect("the status serializes");
        self.records.insert(key.to_owned(), status);
    }

    // --- Chats -------------------------------------------------------------

    /// Takes in a chat. Gives how many of its messages wait for the user;
    /// `None` for one that this phone does not take.
    async fn conversation(&mut self, theirs: ConversationRecord) -> Result<Option<u64>> {
        let Some(room) = &theirs.room_id else {
            return Ok(None);
        };
        // One that the user deleted on this phone stays gone.
        let leaving = format!("{}{room}", Leaving::PREFIX);
        if self.at(&leaving).await?.is_some() {
            return Ok(None);
        }
        let ours = self.archive.conversation(&theirs.id).await?;
        let ours = ours.filter(|ours| !is_bare(ours));
        let chat = match (ours.map(|ours| Chat::from_record(&ours)), Chat::from_record(&theirs)) {
            (Some(Some(ours)), Some(theirs)) if ours.is_with_another(&theirs) => return Ok(None),
            (Some(Some(mut ours)), Some(mut theirs)) => {
                self.leave_out_what_was_read(&ours, &mut theirs).await?;
                ours.take_in(theirs);
                if ours.past.is_some() {
                    self.catch_up(&mut ours).await?;
                }
                Some(ours)
            }
            (Some(Some(ours)), None) if is_bare(&theirs) => Some(ours),
            (None, Some(mut theirs)) => {
                theirs.past = None;
                // This phone tells the peer itself.
                theirs.rotations_told = 0;
                self.catch_up(&mut theirs).await?;
                theirs.record_unread = theirs.state != ChatState::Incoming;
                Some(theirs)
            }
            (None, None) if is_bare(&theirs) => None,
            // One of the two is from a later version of the app.
            _ => return Ok(None),
        };
        let Some(chat) = chat else {
            self.chats.push(theirs);
            return Ok(Some(0));
        };
        let is_active = chat.state == ChatState::Active;
        self.chats.push(chat.to_record());
        let delivery = self.delivery_of(&theirs.id).await?.as_ref().filter(|_| is_active);
        Ok(Some(delivery.map_or(0, |delivery| delivery.waiting_for_user() as u64)))
    }

    /// What came late to the other phone is not unread any more once the user
    /// has seen it on this one.
    async fn leave_out_what_was_read(&self, ours: &Chat, theirs: &mut Chat) -> Result<()> {
        for late in theirs.came_late.keys().cloned().collect::<Vec<_>>() {
            let here = self.archive.message(&ours.id(), &late).await?;
            let is_read = |here: MessageRecord| ours.has_read(&Place::of(&here));
            if here.is_some_and(is_read) {
                theirs.came_late.remove(&late);
            }
        }
        Ok(())
    }

    /// Has the engine look back at a chat that this phone had not, or not
    /// from its beginning. It passed over what its syncs brought of the chat
    /// by now, or could not open it, and no other sync brings it again. What
    /// a blocked account wrote is not heard.
    async fn catch_up(&self, chat: &mut Chat) -> Result<()> {
        let block = format!("{}{}", Block::PREFIX, chat.peer);
        chat.gaps = match self.at(&block).await? {
            None => vec![TimelineGap::whole_timeline()],
            Some(_) => Vec::new(),
        };
        chat.past.get_or_insert(Past {
            read_to: chat.read_to.clone(),
            ..Past::before(self.now)
        });
        // The answer to the settings of this side says what the room does
        // not: those of the peer, and what its phone took back.
        chat.policy_due |= chat.state == ChatState::Active;
        Ok(())
    }
}

impl Core {
    /// Brings together what imports added in parts: the chats with the same
    /// peer. A room that is a chat by now, or was left, is no invitation any
    /// more, and an account that the user blocked on the other phone does not
    /// ask. A chat that the user deleted there goes.
    ///
    /// Every start does this: nothing says whether there was an import.
    pub fn fit_together(&mut self) {
        for peer in self.peers() {
            self.fit_together_with(&peer);
        }
        for id in keys_where(&self.chats, |chat| self.leaving.contains_key(&chat.room_id)) {
            self.remove(&id);
        }
        let is_blocked = |user: &UserId| self.blocks.contains_key(user);
        let invites = keys_where(&self.invites, |invite| {
            self.knows(&invite.room_id) || is_blocked(&invite.inviter)
        });
        let requests = keys_where(&self.requests, |waiting| is_blocked(&waiting.sender));
        let set_aside = keys_where(&self.leaving, |leaving| {
            leaving.unanswered.as_ref().is_some_and(is_blocked)
        });
        for room in invites {
            self.forget_invite(&room);
        }
        for (room, sender) in requests {
            self.forget_request(&room, &sender);
        }
        for room in set_aside {
            self.forget_set_aside(&room);
        }
    }
}

/// Whether the peer has not confirmed the message with this
/// [`OutgoingStatus`], as far as the phone knows that wrote it.
fn is_open(status: &[u8]) -> bool {
    serde_json::from_slice::<OutgoingStatus>(status).is_ok_and(|status| status.state != OutgoingState::Delivered)
}

/// The entry that `value` holds, if its key is `key`.
fn entry<T: Entry>(key: &str, value: &[u8]) -> Option<T> {
    let rest = key.strip_prefix(T::PREFIX)?;
    T::from_bytes(value).filter(|entry| entry.suffix() == rest)
}
