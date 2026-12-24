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
//!   that the user blocked on either phone stays blocked.
//! - Of a chat that is new to this phone, all that the server has is missing
//!   ([`super::gaps`]), also what the syncs of this phone brought before the
//!   backup came.
//!
//! The engine is not running meanwhile. Its next start brings together what
//! came in several parts, and drops what an import that ended early left
//! alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::json;
use usir_types::archive::{ArchiveRow, ConversationRecord, ImportSource, ModuleImport, ModuleImported, Mutation};
use usir_types::matrix::TimelineGap;
use usir_types::{Archive, Clock, ConversationId, MessageId, Result, Timestamp, UserId};

use super::Block;
use super::incoming::{Invite, Waiting};
use super::messages::Later;
use super::peers::Known;
use super::rooms::Leaving;
use super::state::{Core, Entry, Kept, keys_where};
use crate::chat::{Chat, ChatState, Registration};
use crate::delivery::{Delivery, OutgoingState, OutgoingStatus, Path, RECORD_MODULE, Saved};

/// Takes in the rows of the direct chats, from a backup file and from the old
/// phone alike.
#[derive(Clone)]
pub struct BackupImport {
    archive: Arc<dyn Archive>,
    clock: Arc<dyn Clock>,
}

impl BackupImport {
    /// For the archive of the account whose backup it is.
    pub fn new(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>) -> Self {
        Self { archive, clock }
    }
}

#[async_trait]
impl ModuleImport for BackupImport {
    async fn import(&self, rows: Vec<ArchiveRow>, from: ImportSource) -> Result<ModuleImported> {
        let mut import = Import {
            archive: &*self.archive,
            from,
            now: self.clock.now(),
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
        let has_chat = match leaving {
            Some(Leaving { room_id, .. }) => self.archive.conversation(&Chat::id_of(&room_id)).await?.is_some(),
            None => false,
        };
        if fits && !has_chat && self.at(&key).await?.is_none() {
            self.records.insert(key, value);
        }
        Ok(fits)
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
            known.registration = Registration::or(ours.registration, known.registration);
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
            let has_status = self.at(&Delivery::outgoing_key(chat, message)).await?.is_some();
            if is_taken_back || (has_status && !is_recall) {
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
        if self.at(&key).await?.is_some() {
            let delivery = self.delivery_of(chat).await?.as_mut().filter(|_| has_arrived);
            if let Some(status) = delivery.and_then(|delivery| delivery.confirm(message, theirs)) {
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
        // A backup from before the account replaced its key says nothing
        // about whose a chat is.
        let is_bare = |record: &ConversationRecord| record.data == json!({});
        let ours = self.archive.conversation(&theirs.id).await?;
        let ours = ours.filter(|ours| !is_bare(ours));
        let chat = match (ours.map(|ours| Chat::from_record(&ours)), Chat::from_record(&theirs)) {
            (Some(Some(ours)), Some(theirs)) if ours.peer != theirs.peer => return Ok(None),
            (Some(Some(mut ours)), Some(theirs)) => {
                ours.take_in(theirs);
                Some(ours)
            }
            (Some(Some(ours)), None) if is_bare(&theirs) => Some(ours),
            (None, Some(mut theirs)) => {
                let block = format!("{}{}", Block::PREFIX, theirs.peer);
                // What the syncs of this phone brought of the room by now, it
                // passed over, and no other sync brings it again. What a
                // blocked account wrote is not heard.
                theirs.gaps = match self.at(&block).await? {
                    None => vec![TimelineGap::whole_timeline()],
                    Some(_) => Vec::new(),
                };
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
}

impl Core {
    /// Brings together what imports added in parts. The chats with a peer go
    /// by the same identity, and hide the address from it or not. A room that
    /// is a chat by now, or was left, is no invitation any more, and an
    /// account that the user blocked on the other phone does not ask.
    ///
    /// Every start does this: nothing says whether there was an import.
    pub fn fit_together(&mut self) {
        let peers: BTreeSet<_> = self.chats.values().map(|chat| chat.peer.clone()).collect();
        for peer in peers {
            let registration = self.registered(&peer);
            let ids = self.with_peer(&peer);
            // The strictest choice counts, and a chat without one follows the
            // default.
            let choices: Vec<_> = ids.iter().map(|id| self.chats[id].hide_ip).collect();
            let mut strictest_first = [Some(true), None, Some(false)].into_iter();
            let hide_ip = strictest_first.find(|choice| choices.contains(choice)).flatten();
            for id in ids {
                let Some(chat) = self.chats.get_mut(&id) else {
                    continue;
                };
                let registration = registration.clone().filter(|counts| *counts != chat.registration);
                if registration.is_none() && chat.hide_ip == hide_ip {
                    continue;
                }
                if let Some(counts) = registration {
                    chat.go_by(counts);
                }
                chat.hide_ip = hide_ip;
                self.unsaved.insert(Kept::Chat(id));
            }
        }
        let is_blocked = |user: &UserId| self.blocks.contains_key(user);
        let invites = keys_where(&self.invites, |invite| {
            self.knows(&invite.room_id) || is_blocked(&invite.inviter)
        });
        let requests = keys_where(&self.requests, |waiting| {
            self.knows(&waiting.room_id) || is_blocked(&waiting.sender)
        });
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

/// The entry that `value` holds, if its key is `key`.
fn entry<T: Entry>(key: &str, value: &[u8]) -> Option<T> {
    let rest = key.strip_prefix(T::PREFIX)?;
    T::from_bytes(value).filter(|entry| entry.suffix() == rest)
}
