// SPDX-License-Identifier: AGPL-3.0-only

//! The archive in memory (WP3), and the conformance suite it shares with the
//! SQLCipher archive in `usir-store`.

pub mod conformance;
mod files;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde_json::Value;
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationKind, ConversationRecord, FileReader, FileRecord, FileRole, FileSpace,
    FileWriter, Imported, MessageRecord, Mutation, Window, draft_record,
};
use usir_types::{Archive, ConversationId, ErrorKind, EventId, FileId, MessageId, Result, Timestamp, UsirError};

use self::files::{Files, MemoryFileReader, MemoryFileWriter};
use crate::broadcast::Subscribers;

/// An [`Archive`] in memory. A commit applies to a copy of the data and
/// replaces the original only when every mutation succeeded, so a failed
/// commit changes nothing.
pub struct MemoryArchive {
    /// Whoever writes a file has it as well.
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    data: Data,
    subscribers: Subscribers<Vec<ArchiveChange>>,
    /// The next commit fails.
    fails: bool,
    /// Whoever calls gives way to others.
    takes_turns: bool,
    /// How many files were begun so far, for their names.
    files_begun: u64,
    /// The files that somebody writes.
    written: HashSet<FileId>,
    /// Test control: see [`MemoryArchive::set_space`].
    space: Option<u64>,
    /// Test control: see [`MemoryArchive::claim_a_picture`].
    claimed: Option<u64>,
    /// Test control: from which byte on a file is damaged, see
    /// [`MemoryArchive::damage_file`].
    damaged: HashMap<FileId, u64>,
}

impl Inner {
    /// Every subscriber gets the changes, unless there are none.
    fn tell(&mut self, changes: &Vec<ArchiveChange>) {
        if !changes.is_empty() {
            self.subscribers.send(changes);
        }
    }
}

#[derive(Clone, Default)]
struct Data {
    conversations: BTreeMap<ConversationId, Conversation>,
    settings: BTreeMap<String, Value>,
    /// Records by module, then by key.
    records: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    files: Files,
}

#[derive(Clone)]
struct Conversation {
    record: ConversationRecord,
    unread: u32,
    messages: HashMap<MessageId, MessageRecord>,
    /// The timeline: (timestamp, id) of every message, in order.
    order: BTreeMap<(Timestamp, MessageId), ()>,
}

impl MemoryArchive {
    /// An empty archive.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                data: Data::default(),
                subscribers: Subscribers::new(),
                fails: false,
                takes_turns: false,
                files_begun: 0,
                written: HashSet::new(),
                space: None,
                claimed: None,
                damaged: HashMap::new(),
            })),
        }
    }

    /// Test control: the next commit fails, as on a full disk, and changes
    /// nothing.
    pub fn fail_next_commit(&self) {
        self.lock().fails = true;
    }

    /// Test control: from now on there is no space for more of any file.
    pub fn fill_up(&self) {
        self.set_space(Some(0));
    }

    /// Test control: there is space again.
    pub fn make_room(&self) {
        self.set_space(None);
    }

    /// Test control: how many bytes more of files there is space for, `None`
    /// for any number of them. What is deleted makes no space.
    pub fn set_space(&self, bytes: Option<u64>) {
        self.lock().space = bytes;
    }

    /// Test control: from now on [`Archive::file_space`] tells of one more
    /// picture, with so many bytes. Nothing else knows of it.
    pub fn claim_a_picture(&self, bytes: u64) {
        self.lock().claimed = Some(bytes);
    }

    /// Test control: how many files there are that belong to nothing.
    pub fn files_of_nobody(&self) -> usize {
        self.lock().data.files.of_nobody()
    }

    /// Test control: what is on the storage is no longer what was written of
    /// this file.
    pub fn damage_file(&self, id: &FileId) {
        self.damage_file_from(id, 0);
    }

    /// Test control: the same from this byte on. What is before it can still
    /// be read.
    pub fn damage_file_from(&self, id: &FileId, byte: u64) {
        self.lock().damaged.insert(id.clone(), byte);
    }

    /// Test control: from now on, whoever reads or writes messages, records
    /// and conversations gives way to others before that, and after a commit,
    /// as with an archive on a disk. Whoever is not polled again from there on
    /// ends as if the app had been closed.
    pub fn take_turns(&self) {
        self.lock().takes_turns = true;
    }

    fn write(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        let mut inner = self.lock();
        if std::mem::take(&mut inner.fails) {
            return Err(UsirError::internal("archive: the disk is full"));
        }
        let mut data = inner.data.clone();
        let mut changes = Vec::new();
        for mutation in mutations {
            data.apply(mutation, &mut changes)?;
        }
        inner.data = data;
        inner.tell(&changes);
        Ok(changes)
    }

    async fn turn(&self) {
        let takes_turns = self.lock().takes_turns;
        if takes_turns {
            tokio::task::yield_now().await;
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for MemoryArchive {
    fn default() -> Self {
        Self::new()
    }
}

fn no_conversation(id: &ConversationId) -> UsirError {
    UsirError::not_found(format!("no conversation {id}"))
}

/// Where a row stands in an export.
fn place(row: &ArchiveRow) -> (u8, &str, &str, u8, Option<(Timestamp, &str)>) {
    match row {
        ArchiveRow::Setting { key, .. } => (0, key, "", 0, None),
        ArchiveRow::Record { module, key, .. } => (1, module, key, 0, None),
        ArchiveRow::Conversation(record) => (2, record.id.as_str(), "", 0, None),
        ArchiveRow::Unread { conversation, .. } => (2, conversation.as_str(), "", 1, None),
        ArchiveRow::Message(message) => (
            2,
            message.conversation.as_str(),
            "",
            2,
            Some((message.timestamp, message.id.as_str())),
        ),
    }
}

impl Data {
    /// Every row of a backup file, in its order.
    fn rows(&self) -> Vec<ArchiveRow> {
        let settings = self.settings.iter().map(|(key, value)| ArchiveRow::Setting {
            key: key.clone(),
            value: value.clone(),
        });
        let records = self.records.iter().flat_map(|(module, records)| {
            records.iter().map(|(key, value)| ArchiveRow::Record {
                module: module.clone(),
                key: key.clone(),
                value: value.clone(),
            })
        });
        let mut rows: Vec<ArchiveRow> = settings.chain(records).filter(ArchiveRow::is_carried).collect();
        for (id, conversation) in &self.conversations {
            rows.push(ArchiveRow::Conversation(conversation.record.clone()));
            if conversation.unread > 0 {
                rows.push(ArchiveRow::Unread {
                    conversation: id.clone(),
                    count: conversation.unread,
                });
            }
            let messages = conversation.order.keys().map(|(_, id)| &conversation.messages[id]);
            rows.extend(messages.cloned().map(ArchiveRow::Message));
        }
        rows
    }

    /// The mutation that adds `row`; `None` when there is something in its
    /// place, and the row is no better.
    fn missing(&self, row: ArchiveRow) -> Option<Mutation> {
        match row {
            ArchiveRow::Setting { key, value } => {
                let value = Some(value);
                (!self.settings.contains_key(&key)).then_some(Mutation::SetSetting { key, value })
            }
            ArchiveRow::Record { module, key, value } => {
                let there = self
                    .records
                    .get(&module)
                    .is_some_and(|records| records.contains_key(&key));
                let value = Some(value);
                (!there).then_some(Mutation::SetRecord { module, key, value })
            }
            ArchiveRow::Conversation(record) => {
                (!self.conversations.contains_key(&record.id)).then_some(Mutation::PutConversation(record))
            }
            ArchiveRow::Unread { conversation, count } => {
                let there = self.conversations.get(&conversation);
                let empty = there.is_some_and(|c| c.messages.is_empty() && c.unread == 0);
                empty.then_some(Mutation::SetUnread { conversation, count })
            }
            ArchiveRow::Message(message) => {
                let conversation = self.conversations.get(&message.conversation)?;
                let is_channel = conversation.record.kind == ConversationKind::Channel;
                let event = message.event_id.as_ref().filter(|_| is_channel);
                let there = event.and_then(|event| conversation.of_event(event));
                match there.or_else(|| conversation.messages.get(&message.id)) {
                    Some(there) => there.better_copy(message).map(Mutation::PutMessage),
                    None => Some(Mutation::InsertMessage(message)),
                }
            }
        }
    }

    fn conversation_mut(&mut self, id: &ConversationId) -> Result<&mut Conversation> {
        self.conversations.get_mut(id).ok_or_else(|| no_conversation(id))
    }

    fn apply(&mut self, mutation: Mutation, changes: &mut Vec<ArchiveChange>) -> Result<()> {
        match mutation {
            Mutation::PutConversation(record) => {
                let id = record.id.clone();
                match self.conversations.get_mut(&id) {
                    Some(existing) => {
                        if existing.record == record {
                            return Ok(());
                        }
                        existing.record = record;
                    }
                    None => {
                        self.conversations.insert(
                            id.clone(),
                            Conversation {
                                record,
                                unread: 0,
                                messages: HashMap::new(),
                                order: BTreeMap::new(),
                            },
                        );
                    }
                }
                changes.push(ArchiveChange::ConversationPut { id });
            }
            Mutation::DeleteConversation(id) => {
                let (module, key) = draft_record(&id);
                let (module, value) = (module.to_owned(), None);
                self.apply(Mutation::SetRecord { module, key, value }, changes)?;
                self.files.go_with(&id, None);
                if self.conversations.remove(&id).is_some() {
                    changes.push(ArchiveChange::ConversationDeleted { id });
                }
            }
            Mutation::InsertMessage(message) => {
                let conversation = self.conversation_mut(&message.conversation)?;
                if !conversation.messages.contains_key(&message.id) {
                    changes.push(ArchiveChange::MessageAdded {
                        conversation: message.conversation.clone(),
                        id: message.id.clone(),
                    });
                    conversation.insert(message);
                }
            }
            Mutation::PutMessage(message) => {
                let conversation = self.conversation_mut(&message.conversation)?;
                let (conversation_id, id) = (message.conversation.clone(), message.id.clone());
                match conversation.messages.get(&id) {
                    Some(existing) if *existing == message => return Ok(()),
                    Some(existing) => {
                        let keeps_files = message.keeps_files_of(existing);
                        conversation.remove(&id);
                        conversation.insert(message);
                        if !keeps_files {
                            self.files.go_with(&conversation_id, Some(&id));
                        }
                        changes.push(ArchiveChange::MessageUpdated {
                            conversation: conversation_id,
                            id,
                        });
                    }
                    None => {
                        conversation.insert(message);
                        changes.push(ArchiveChange::MessageAdded {
                            conversation: conversation_id,
                            id,
                        });
                    }
                }
            }
            Mutation::DeleteMessage {
                conversation: conversation_id,
                id,
            } => {
                let conversation = self.conversation_mut(&conversation_id)?;
                if conversation.remove(&id) {
                    self.files.go_with(&conversation_id, Some(&id));
                    changes.push(ArchiveChange::MessageDeleted {
                        conversation: conversation_id,
                        id,
                    });
                }
            }
            Mutation::SetUnread {
                conversation: conversation_id,
                count,
            } => {
                let conversation = self.conversation_mut(&conversation_id)?;
                if conversation.unread != count {
                    conversation.unread = count;
                    changes.push(ArchiveChange::UnreadChanged {
                        conversation: conversation_id,
                        count,
                    });
                }
            }
            Mutation::SetSetting { key, value } => {
                let changed = match value {
                    Some(value) => self.settings.insert(key.clone(), value.clone()).as_ref() != Some(&value),
                    None => self.settings.remove(&key).is_some(),
                };
                if changed {
                    changes.push(ArchiveChange::SettingChanged { key });
                }
            }
            Mutation::SetRecord { module, key, value } => {
                let records = self.records.entry(module.clone()).or_default();
                let changed = match value {
                    Some(value) => records.insert(key.clone(), value.clone()).as_ref() != Some(&value),
                    None => records.remove(&key).is_some(),
                };
                if changed {
                    changes.push(ArchiveChange::RecordChanged { module, key });
                }
            }
            Mutation::PutFile { id, owner } => self.put_file(id, owner, changes)?,
            Mutation::SetFileNote { id, module, value } => self.note_file(&id, module, value)?,
            Mutation::DeleteFile { id } => self.delete_file(&id, changes),
            Mutation::ClearFiles { conversation, role } => self.clear_files(&conversation, role, changes),
            Mutation::TrimCopies { bytes } => self.trim_copies(bytes),
        }
        Ok(())
    }
}

impl Conversation {
    fn of_event(&self, event: &EventId) -> Option<&MessageRecord> {
        let is_it = |message: &&MessageRecord| message.event_id.as_ref() == Some(event);
        let by_id = self.messages.get(&MessageId::of_event(event)).filter(is_it);
        by_id.or_else(|| self.messages.values().find(is_it))
    }

    fn insert(&mut self, message: MessageRecord) {
        self.order.insert((message.timestamp, message.id.clone()), ());
        self.messages.insert(message.id.clone(), message);
    }

    fn remove(&mut self, id: &MessageId) -> bool {
        match self.messages.remove(id) {
            Some(message) => {
                self.order.remove(&(message.timestamp, message.id));
                true
            }
            None => false,
        }
    }

    fn window(&self, window: Window) -> Result<Vec<MessageRecord>> {
        let pick = |key: &(Timestamp, MessageId)| self.messages[&key.1].clone();
        let anchor_key = |anchor: &MessageId| {
            self.messages
                .get(anchor)
                .map(|message| (message.timestamp, message.id.clone()))
                .ok_or_else(|| {
                    UsirError::new(
                        ErrorKind::NotFound,
                        usir_types::error::codes::NOT_FOUND,
                        "no anchor message",
                    )
                })
        };
        Ok(match window {
            Window::Latest { limit } => {
                let mut newest: Vec<_> = self.order.keys().rev().take(limit).map(pick).collect();
                newest.reverse();
                newest
            }
            Window::Before { anchor, limit } => {
                let key = anchor_key(&anchor)?;
                let mut before: Vec<_> = self
                    .order
                    .range(..key)
                    .rev()
                    .take(limit)
                    .map(|(key, _)| pick(key))
                    .collect();
                before.reverse();
                before
            }
            Window::After { anchor, limit } => {
                let key = anchor_key(&anchor)?;
                self.order
                    .range(key..)
                    .skip(1)
                    .take(limit)
                    .map(|(key, _)| pick(key))
                    .collect()
            }
            Window::Since { position, limit } => {
                let later = self.order.keys().rev().take_while(|(time, _)| *time > position);
                let mut later: Vec<_> = later.collect();
                later.reverse();
                later.into_iter().take(limit).map(pick).collect()
            }
        })
    }
}

#[async_trait]
impl Archive for MemoryArchive {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        for mutation in &mutations {
            mutation.check()?;
        }
        self.turn().await;
        let written = self.write(mutations);
        self.turn().await;
        written
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        self.turn().await;
        Ok(self.lock().data.conversations.get(id).map(|c| c.record.clone()))
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        let mut all: Vec<_> = self
            .lock()
            .data
            .conversations
            .values()
            .map(|c| c.record.clone())
            .collect();
        all.sort_by(|a, b| b.last_activity.cmp(&a.last_activity).then_with(|| a.id.cmp(&b.id)));
        Ok(all)
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        self.turn().await;
        Ok(self
            .lock()
            .data
            .conversations
            .get(conversation)
            .and_then(|c| c.messages.get(id).cloned()))
    }

    async fn message_of_event(&self, conversation: &ConversationId, event: &EventId) -> Result<Option<MessageRecord>> {
        self.turn().await;
        let inner = self.lock();
        let conversation = inner.data.conversations.get(conversation);
        Ok(conversation
            .and_then(|conversation| conversation.of_event(event))
            .cloned())
    }

    async fn messages_stamped(&self, conversation: &ConversationId, stamp: &str) -> Result<Vec<MessageRecord>> {
        self.turn().await;
        let inner = self.lock();
        let Some(conversation) = inner.data.conversations.get(conversation) else {
            return Ok(Vec::new());
        };
        let messages = conversation.order.keys().map(|(_, id)| &conversation.messages[id]);
        let stamped = messages.filter(|message| message.marks().stamp.as_deref() == Some(stamp));
        Ok(stamped.cloned().collect())
    }

    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        self.turn().await;
        let inner = self.lock();
        inner
            .data
            .conversations
            .get(conversation)
            .ok_or_else(|| no_conversation(conversation))?
            .window(window)
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        self.turn().await;
        Ok(self.lock().data.conversations.get(conversation).map_or(0, |c| c.unread))
    }

    async fn total_unread(&self) -> Result<u64> {
        Ok(self
            .lock()
            .data
            .conversations
            .values()
            .map(|c| u64::from(c.unread))
            .sum())
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        Ok(self.lock().data.settings.get(key).cloned())
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        self.turn().await;
        Ok(self
            .lock()
            .data
            .records
            .get(module)
            .and_then(|records| records.get(key).cloned()))
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        self.turn().await;
        let inner = self.lock();
        Ok(inner
            .data
            .records
            .get(module)
            .map(|records| {
                records
                    .range(prefix.to_owned()..)
                    .take_while(|(key, _)| key.starts_with(prefix))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.lock().subscribers.subscribe([])
    }

    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        let rows = self.lock().data.rows();
        let after = after.map(place);
        let rest = rows
            .into_iter()
            .filter(|row| after.is_none_or(|after| place(row) > after));
        Ok(rest.take(limit).collect())
    }

    async fn import(&self, rows: Vec<ArchiveRow>) -> Result<Imported> {
        let mut inner = self.lock();
        let mut changes = Vec::new();
        let mut imported = Imported::default();
        for row in rows {
            let conversation = match &row {
                ArchiveRow::Unread { conversation, .. } => Some(conversation),
                ArchiveRow::Message(message) => Some(&message.conversation),
                _ => None,
            };
            let known = conversation.is_none_or(|id| inner.data.conversations.contains_key(id));
            if !known || !row.is_carried() {
                imported.skipped += 1;
                continue;
            }
            let before = changes.len();
            if let Some(mutation) = inner.data.missing(row) {
                inner.data.apply(mutation, &mut changes)?;
            }
            imported.added += u64::from(changes.len() > before);
        }
        inner.tell(&changes);
        Ok(imported)
    }

    async fn create_file(&self, size: Option<u64>) -> Result<Box<dyn FileWriter>> {
        Ok(Box::new(MemoryFileWriter::create(size, &self.inner)?))
    }

    async fn resume_file(&self, id: &FileId) -> Result<Box<dyn FileWriter>> {
        Ok(Box::new(MemoryFileWriter::resume(id, &self.inner)?))
    }

    async fn open_file(&self, id: &FileId) -> Result<Arc<dyn FileReader>> {
        Ok(Arc::new(MemoryFileReader::open(id, &self.inner)?))
    }

    async fn files_of(&self, conversation: &ConversationId, messages: &[MessageId]) -> Result<Vec<FileRecord>> {
        Ok(self.lock().data.files.of_messages(conversation, messages))
    }

    async fn copied_file(&self, name: &str) -> Result<Option<FileRecord>> {
        Ok(self.lock().data.files.copy(name))
    }

    async fn noted_files(&self, module: &str) -> Result<Vec<FileRecord>> {
        Ok(self.lock().data.files.noted(module))
    }

    async fn message_files(&self, after: Option<&FileId>, limit: usize) -> Result<Vec<FileRecord>> {
        Ok(self.lock().data.files.after(after, limit))
    }

    /// What the messages and the records say, and nothing for the rest.
    async fn bytes(&self) -> Result<u64> {
        let inner = self.lock();
        let messages = inner.data.conversations.values().flat_map(|c| c.messages.values());
        let messages = messages.map(|message| message.content.to_string().len());
        let records = inner.data.records.values().flat_map(BTreeMap::values).map(Vec::len);
        Ok(messages.chain(records).sum::<usize>() as u64)
    }

    async fn file_space(&self) -> Result<Vec<FileSpace>> {
        let inner = self.lock();
        let claimed = inner.claimed.map(|bytes| FileSpace {
            conversation: ConversationId::new("claimed"),
            role: FileRole::Picture,
            files: 1,
            bytes,
            begun_bytes: 0,
        });
        Ok(inner.data.files.space().into_iter().chain(claimed).collect())
    }

    async fn copied_bytes(&self) -> Result<u64> {
        Ok(self.lock().data.files.copied_bytes())
    }
}

/// The harness that runs the archive conformance suite against
/// [`MemoryArchive`].
#[derive(Default)]
pub struct MemoryArchiveHarness;

#[async_trait]
impl conformance::ArchiveHarness for MemoryArchiveHarness {
    async fn open(&self) -> Arc<dyn Archive> {
        Arc::new(MemoryArchive::new())
    }
}

#[cfg(test)]
mod tests;
