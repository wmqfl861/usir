// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages: which ones this phone gets from the peer's, and
//! which ones it gives.
//!
//! A message comes on its own, and shows at once. The phone that lacks its
//! files asks for them and says from which byte on, so what broke off goes on
//! over the next channel. Pictures, voice messages and smaller files come by
//! themselves, the others once the user asks for them. The peer gets the
//! receipt for the message when all of them are here, or do not come.
//!
//! What carries them, [`give`] and [`Taker`], works apart from the state of
//! the engine: it hears what is wanted, and says what became of it.

use std::collections::{BTreeMap, BTreeSet};
use std::slice;
use std::sync::Arc;

use futures::FutureExt;
use futures::channel::mpsc;
use futures::lock::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_types::archive::{FileOwner, FileReader, FileRecord, FileRole, MessageRecord, Mutation};
use usir_types::content::codes::NOT_AS_SENT;
use usir_types::content::{SaidFile, files_of};
use usir_types::{ConversationId, ErrorKind, ErrorParams, FileId, MessageId, Result, Transport, UsirError};

use super::giving::{self, Order};
use super::messages::may_use_server;
use super::state::{Core, Entry, Kept};
use super::taking::{Fate, News, Taker, Wanted};
use crate::chat::ChatState;
use crate::codes;
use crate::delivery::{Delivery, IncomingMsg, Path, RECORD_MODULE};
use crate::frame::{Body, FileGet, FilePart, FileStop};

/// Files up to this size come by themselves.
const BY_ITSELF: u64 = 20 << 20;
/// And those of one chat, until the user looks at it, only up to this size
/// together: nobody can fill up the phone of somebody who is not there.
const BY_THEMSELVES: u64 = 200 << 20;
/// How many messages of a chat can wait for the user to ask for their files.
/// The first of more count as received: a receipt can name only so many that
/// are not.
const LEFT_OPEN: usize = 32;

/// A message of the peer of which something is not here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Want {
    chat: ConversationId,
    message: MessageId,
    /// Its own file comes, and not only the small version of its image.
    whole: bool,
    /// The files that are not here, and may still come.
    #[serde(skip)]
    open: Vec<SaidFile>,
    /// Why none comes on the channel that there is.
    #[serde(skip)]
    hitch: Option<Hitch>,
    /// What became of its own file, when that does not come.
    #[serde(skip)]
    lost: Option<FileState>,
}

#[derive(Clone, Debug, PartialEq)]
enum Hitch {
    /// The peer's phone cannot give it now.
    Refused,
    /// This phone cannot take it.
    Failed(UsirError),
}

/// How far the file of a message of the peer is that is not on this phone
/// ([`Engine::files`](super::Engine::files)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    /// It comes now.
    Coming,
    /// It comes by itself once the peer's phone can be reached.
    Paused,
    /// It did not come. It does once the user asks for it again, if that can
    /// help at all.
    Failed(UsirError),
    /// The peer's phone does not have it any more either.
    Gone,
}

/// What carries the files over one channel.
pub(super) struct Carriers {
    giver: mpsc::UnboundedSender<Order>,
    taker: mpsc::UnboundedSender<Vec<Wanted>>,
    /// What `taker` heard last.
    wanted: Vec<Wanted>,
}

/// One of the messages with files.
type Key = (ConversationId, MessageId);

/// What gives a message its files, in the commit that it comes with.
pub(super) type Files = Box<dyn FnOnce(&ConversationId, &MessageId) -> Vec<Mutation> + Send>;

/// Who writes the files of a chat: one at a time.
pub(super) type Turn = Arc<Mutex<()>>;

/// Which file of its message one with this role is.
pub(super) fn part_of(role: FileRole) -> FilePart {
    match role {
        FileRole::Small => FilePart::Small,
        FileRole::Picture | FileRole::Document | FileRole::Voice => FilePart::Whole,
    }
}

/// Which file of its message this is.
pub(super) fn part_in(file: &FileRecord) -> Option<FilePart> {
    match &file.owner {
        FileOwner::Message { role, .. } => Some(part_of(*role)),
        FileOwner::Copy { .. } => None,
    }
}

impl Want {
    fn new((chat, message): &Key, whole: bool, open: Vec<SaidFile>) -> Self {
        Self {
            chat: chat.clone(),
            message: message.clone(),
            whole,
            open,
            hitch: None,
            lost: None,
        }
    }

    fn key(&self) -> Key {
        (self.chat.clone(), self.message.clone())
    }

    /// The files that are to come.
    fn files(&self) -> impl Iterator<Item = &SaidFile> {
        self.open
            .iter()
            .filter(|file| self.whole || file.role == FileRole::Small)
    }

    /// Whether the peer's phone can help.
    fn waits(&self) -> bool {
        !matches!(self.hitch, Some(Hitch::Failed(_))) && self.files().next().is_some()
    }

    /// Whether something is left to come, now or when the user asks for it.
    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }
}

impl Entry for Want {
    const PREFIX: &'static str = "files/";

    fn suffix(&self) -> String {
        format!("{}/{}", self.chat, self.message)
    }
}

impl Core {
    // --- What this phone gets ----------------------------------------------

    /// Reads back which files are to come, and notes the files that the peer
    /// does not have yet: those of a backup bear no note.
    pub async fn load_files(&mut self) -> Result<()> {
        for want in self.read::<Want>().await? {
            let key = want.key();
            let message = self.message(&key.0, &key.1).await?;
            let content = message.map(|message| message.content).unwrap_or_default();
            let open = self.lacks(&key, &content).await?;
            self.wants.insert(key.clone(), Want { open, ..want });
            self.see_whether_all_is_here(&key);
        }
        let given = self.not_given().into_iter().filter(|key| self.may_come(&key.0));
        let not_given: BTreeSet<Key> = given.collect();
        for key in &not_given {
            for file in self.files_in(key).await? {
                if !file.notes.contains_key(RECORD_MODULE) {
                    self.write(&key.0, [note(&file.id, Some(true))]);
                }
            }
        }
        // Nobody could tell before whether an event shows the files of these.
        for file in self.deps.archive.noted_files(RECORD_MODULE).await? {
            if let FileOwner::Message { conversation, id, .. } = file.owner
                && !not_given.contains(&(conversation.clone(), id.clone()))
            {
                self.unsaved.insert(Kept::Given(conversation, id));
            }
        }
        Ok(())
    }

    /// Whether files may still come in a chat.
    fn may_come(&self, id: &ConversationId) -> bool {
        self.chats.get(id).is_some_and(|chat| chat.state == ChatState::Active)
    }

    /// The files of a message that the archive has, or some of.
    async fn files_in(&self, (id, message): &Key) -> Result<Vec<FileRecord>> {
        self.deps.archive.files_of(id, slice::from_ref(message)).await
    }

    /// The files that a message says it has and that are not here.
    async fn lacks(&self, key: &Key, content: &Value) -> Result<Vec<SaidFile>> {
        let mut said = files_of(content);
        if !said.is_empty() {
            let mut here = self.files_in(key).await?;
            here.retain(|file| file.size.is_some());
            said.retain(|said| !here.iter().any(|file| part_in(file) == Some(part_of(said.role))));
        }
        Ok(said)
    }

    /// The same for a message that has just come on `path`. The archive has
    /// `known` with its ID, and keeps that.
    pub async fn comes_without(
        &self,
        id: &ConversationId,
        msg: &IncomingMsg,
        path: Path,
        known: Option<&MessageRecord>,
    ) -> Vec<SaidFile> {
        // The server has the files of what comes from there.
        if path == Path::Server {
            return Vec::new();
        }
        let Some(known) = known else {
            return files_of(&Value::Object(msg.content.clone()));
        };
        let open = self.lacks(&(id.clone(), msg.id.clone()), &known.content).await;
        // What is here after all is found then.
        open.unwrap_or_else(|_| files_of(&known.content))
    }

    /// A message has come without the files in `open`.
    pub fn want(&mut self, id: &ConversationId, message: &MessageId, open: Vec<SaidFile>) {
        let key = (id.clone(), message.clone());
        let is_known = self.wants.get(&key).is_some_and(|want| want.lost.is_none());
        if is_known || !self.waits_for_files(&key) {
            return;
        }
        let whole = own_file(&open).is_none_or(|file| self.comes_by_itself(id, file.size));
        self.wants.insert(key.clone(), Want::new(&key, whole, open));
        self.unsaved.insert(Kept::Want(key.0, key.1));
        self.leave_open(id);
    }

    /// Whether the peer gets the receipt for a message only once its files
    /// are here.
    fn waits_for_files(&self, (id, message): &Key) -> bool {
        let line = self.lines.get(id);
        line.is_some_and(|line| line.coming().any(|coming| coming == message))
    }

    /// Whether a file comes without the user having asked for it.
    fn comes_by_itself(&mut self, id: &ConversationId, size: u64) -> bool {
        let Some(chat) = self.chats.get_mut(id) else {
            return false;
        };
        let together = chat.unasked.saturating_add(size);
        let comes = size <= BY_ITSELF && together <= BY_THEMSELVES;
        // The user sees those that come while the chat is on the screen.
        if comes && !self.on_screen.contains_key(id) {
            chat.unasked = together;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        comes
    }

    /// Lets only so many messages of a chat wait for the user.
    fn leave_open(&mut self, id: &ConversationId) {
        let waits_for_user = |want: &&Want| want.is_open() && want.files().next().is_none();
        let waiting: Vec<Key> = self.wants_of(id).filter(waits_for_user).map(Want::key).collect();
        // Their IDs are in the order of the time.
        for key in &waiting[..waiting.len().saturating_sub(LEFT_OPEN)] {
            self.do_without(key);
        }
    }

    /// The message counts as received, and its files come only if the user
    /// asks for them later.
    fn do_without(&mut self, key: &Key) {
        self.wants.remove(key);
        self.no_more_to_come(key);
    }

    fn no_more_to_come(&mut self, key: &Key) {
        self.unsaved.insert(Kept::Want(key.0.clone(), key.1.clone()));
        self.deliver(&key.0, |line, _| line.on_files(&key.1));
    }

    fn see_whether_all_is_here(&mut self, key: &Key) {
        let Some(want) = self.wants.get(key).filter(|want| !want.is_open()) else {
            return;
        };
        if want.lost.is_none() {
            self.wants.remove(key);
        }
        self.no_more_to_come(key);
    }

    fn wants_of(&self, id: &ConversationId) -> impl Iterator<Item = &Want> {
        let wants = self.wants.range((id.clone(), MessageId::new(""))..);
        wants.map(|(_, want)| want).take_while(move |want| want.chat == *id)
    }

    /// Whether files of a chat wait for a channel.
    pub fn waits_for_giver(&self, id: &ConversationId) -> bool {
        self.wants_of(id).any(Want::waits)
    }

    /// Whether the channel of a chat, if it has one, takes a file of this
    /// size.
    fn takes(&self, id: &ConversationId, size: u64) -> bool {
        let limit = self.lines.get(id).and_then(Delivery::file_limit);
        limit.is_some_and(|limit| size <= limit)
    }

    /// A channel is up, with one for `files`. What did not come on the one
    /// before may do so now.
    pub fn carry(&mut self, id: &ConversationId, messages: &Arc<dyn Transport>, files: Arc<dyn Transport>) -> Carriers {
        for want in self.wants.values_mut().filter(|want| want.chat == *id) {
            want.hitch = None;
        }
        let (giver, give) = mpsc::unbounded();
        let (taker, take) = mpsc::unbounded();
        let giving = giving::give(messages.clone(), files.clone(), give);
        self.loose_ends.push(giving.map(|()| None));
        let taking = Taker {
            archive: self.deps.archive.clone(),
            chat: id.clone(),
            messages: messages.clone(),
            news: self.news.clone(),
        };
        let turn = self.turns.entry(id.clone()).or_default().clone();
        self.loose_ends.push(taking.run(files, take, turn).map(|()| None));
        Carriers {
            giver,
            taker,
            wanted: Vec::new(),
        }
    }

    /// Says on every channel which files are to come there. The archive has
    /// their messages by now.
    pub fn order_files(&mut self) {
        for id in self.connections.keys().cloned().collect::<Vec<_>>() {
            let wants = self.wants_of(&id).filter(|want| want.hitch.is_none());
            let wanted = wants.flat_map(|want| {
                want.files().map(|file| Wanted {
                    message: want.message.clone(),
                    file: *file,
                })
            });
            let wanted: Vec<Wanted> = wanted.filter(|wanted| self.takes(&id, wanted.file.size)).collect();
            if let Some(carriers) = self.carriers(&id).filter(|carriers| carriers.wanted != wanted) {
                // One that has ended says so by itself.
                let _ = carriers.taker.unbounded_send(wanted.clone());
                carriers.wanted = wanted;
            }
        }
    }

    /// Whether files of a message are to come.
    pub fn has_want(&self, key: &Key) -> bool {
        self.wants.get(key).is_some_and(Want::is_open)
    }

    /// Something changed about messages in the archive. A file that was to
    /// come from the peer's phone may be here now, from the server.
    pub async fn on_updated(&mut self, messages: Vec<Key>) {
        for key in messages
            .into_iter()
            .filter(|key| self.has_want(key))
            .collect::<Vec<_>>()
        {
            let message = self.message(&key.0, &key.1).await.ok().flatten();
            let content = message.map(|message| message.content).unwrap_or_default();
            // When the archive cannot tell now, the file comes once more.
            let Ok(open) = self.lacks(&key, &content).await else {
                continue;
            };
            if let Some(want) = self.wants.get_mut(&key) {
                want.open.retain(|file| open.contains(file));
            }
            self.see_whether_all_is_here(&key);
        }
    }

    /// Something became of a file that was to come.
    pub fn on_file(&mut self, news: News) {
        let file = news.wanted.file;
        let (key, part) = ((news.chat, news.wanted.message), part_of(file.role));
        // It may be about another one, which the message had when nobody
        // vouched for it.
        let Some(want) = self.wants.get_mut(&key).filter(|want| want.open.contains(&file)) else {
            return;
        };
        match news.fate {
            Fate::Here => self.is_settled(&key, part, None),
            Fate::NotAsSent => {
                let error = UsirError::new(ErrorKind::Internal, NOT_AS_SENT, "the peer's phone gave another file");
                self.is_settled(&key, part, Some(FileState::Failed(error)));
            }
            Fate::Failed(error) => want.hitch = Some(Hitch::Failed(error)),
        }
    }

    /// Nothing more is to come of a file: it is here, or else `lost` says
    /// what became of it.
    fn is_settled(&mut self, key: &Key, part: FilePart, lost: Option<FileState>) {
        let Some(want) = self.wants.get_mut(key) else {
            return;
        };
        want.open.retain(|file| part_of(file.role) != part);
        if part == FilePart::Whole {
            want.lost = lost;
        }
        self.see_whether_all_is_here(key);
    }

    /// The files of `message` do not come any more.
    pub fn forget_want(&mut self, id: &ConversationId, message: &MessageId) {
        let key = (id.clone(), message.clone());
        if self.wants.remove(&key).is_some() {
            self.unsaved.insert(Kept::Want(key.0, key.1));
        }
    }

    /// Nothing goes in a chat any more, in either direction.
    pub fn no_more_files(&mut self, id: &ConversationId) {
        for (_, message) in self.wants_of(id).map(Want::key).collect::<Vec<_>>() {
            self.forget_want(id, &message);
        }
        let given = self.not_given().into_iter().filter(|(chat, _)| chat == id);
        self.unsaved
            .extend(given.map(|(chat, message)| Kept::Given(chat, message)));
    }

    // --- What the user says ------------------------------------------------

    /// The user asks for the file of a message.
    pub async fn download(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        let peer = self.chat(id)?.peer.clone();
        let key = (id.clone(), message.clone());
        let record = self.message(id, message).await?.filter(|record| record.sender == peer);
        let content = record.map(|record| record.content).unwrap_or_default();
        if own_file(&files_of(&content)).is_none() {
            return Err(UsirError::not_found("no message of the peer with a file"));
        }
        let open = self.lacks(&key, &content).await?;
        if own_file(&open).is_none() {
            return Ok(());
        }
        let mut want = Want::new(&key, true, open);
        if !self.may_come(id) {
            want.open.clear();
            want.lost = Some(FileState::Gone);
        }
        self.wants.insert(key, want);
        self.unsaved.insert(Kept::Want(id.clone(), message.clone()));
        Ok(())
    }

    /// The user does without the file of a message for now. What is here of
    /// it stays.
    pub fn cancel_download(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        self.chat(id)?;
        let key = (id.clone(), message.clone());
        if !self.waits_for_files(&key) {
            self.forget_want(id, message);
        } else if let Some(want) = self.wants.get_mut(&key) {
            want.whole = false;
            self.unsaved.insert(Kept::Want(key.0, key.1));
            self.leave_open(id);
        }
        Ok(())
    }

    /// The files of a chat that are to come, and those that did not.
    pub fn files(&self, id: &ConversationId) -> BTreeMap<MessageId, FileState> {
        let coming = |want: &Want| {
            let file = own_file(&want.open).filter(|_| want.whole)?;
            Some(match &want.hitch {
                Some(Hitch::Failed(error)) => FileState::Failed(error.clone()),
                None if self.takes(id, file.size) => FileState::Coming,
                None | Some(Hitch::Refused) => FileState::Paused,
            })
        };
        let of_want = |want: &Want| {
            let state = want.lost.clone().or_else(|| coming(want))?;
            Some((want.message.clone(), state))
        };
        self.wants_of(id).filter_map(of_want).collect()
    }

    // --- What this phone gives ---------------------------------------------

    /// The messages with files that the peers have not confirmed.
    fn not_given(&self) -> Vec<Key> {
        let of_line = |(id, line): (&ConversationId, &Delivery)| {
            let messages = line.unconfirmed().filter(|message| message.largest_file.is_some());
            messages.map(|message| (id.clone(), message.id)).collect::<Vec<_>>()
        };
        self.lines.iter().flat_map(of_line).collect()
    }

    /// Has the user clear the files of a message again.
    pub async fn unnote(&self, id: &ConversationId, message: &MessageId) -> Result<Vec<Mutation>> {
        let files = self.files_in(&(id.clone(), message.clone())).await?;
        Ok(files.iter().map(|file| note(&file.id, None)).collect())
    }

    /// The peer asks for a file.
    pub async fn on_file_get(&mut self, id: &ConversationId, get: FileGet) {
        let which = (MessageId::new(get.message_id.clone()), get.part());
        match self.to_give(id, &which).await {
            Ok(reader) => self.order(id, Order::Send(which, reader, get.offset)),
            Err(gone) => {
                let (message_id, part) = (get.message_id, get.part);
                self.send_frame(id, Body::FileStop(FileStop { message_id, part, gone }));
            }
        }
    }

    /// The file that the peer asks for; it can have those of the user's
    /// messages in this chat. Otherwise whether that is so for good, and no
    /// more: not what other messages there are.
    async fn to_give(&self, id: &ConversationId, which: &giving::Which) -> Result<Arc<dyn FileReader>, bool> {
        const NOT_NOW: bool = false;
        const GONE: bool = true;
        let (message, part) = which;
        let record = self.message(id, message).await.map_err(|_| NOT_NOW)?;
        let record = record.filter(|record| record.sender == self.me).ok_or(GONE)?;
        let mut said = files_of(&record.content).into_iter();
        let said = said.find(|said| part_of(said.role) == *part).ok_or(GONE)?;
        if !self.takes(id, said.size) {
            return Err(NOT_NOW);
        }
        let files = self
            .files_in(&(id.clone(), message.clone()))
            .await
            .map_err(|_| NOT_NOW)?;
        let mut files = files.into_iter().filter(|file| file.size == Some(said.size));
        let file = files.find(|file| part_in(file) == Some(*part)).ok_or(GONE)?;
        self.deps.archive.open_file(&file.id).await.map_err(|_| NOT_NOW)
    }

    /// One side does without a file on this channel: the one that asked for
    /// it, or the one that has the message.
    pub async fn on_file_stop(&mut self, id: &ConversationId, stop: FileStop) {
        let (key, part) = ((id.clone(), MessageId::new(stop.message_id.clone())), stop.part());
        self.order(id, Order::Stop((key.1.clone(), part)));
        let waits = |want: &&mut Want| want.open.iter().any(|file| part_of(file.role) == part);
        let Some(want) = self.wants.get_mut(&key).filter(waits) else {
            return;
        };
        if !stop.gone {
            want.hitch = Some(Hitch::Refused);
            return;
        }
        // Nobody can do anything with a part of it.
        let files = self.files_in(&key).await.unwrap_or_default().into_iter();
        let parts = files.filter(|file| file.size.is_none() && part_in(file) == Some(part));
        self.write(id, parts.map(|file| Mutation::DeleteFile { id: file.id }));
        self.is_settled(&key, part, Some(FileState::Gone));
    }

    /// The user took a message back: its files do not go any further.
    pub fn stop_giving(&mut self, id: &ConversationId, message: &MessageId) {
        for part in [FilePart::Whole, FilePart::Small] {
            self.order(id, Order::Stop((message.clone(), part)));
        }
    }

    /// Tells what gives the files on the channel of a chat, if there is one.
    pub fn order(&mut self, id: &ConversationId, order: Order) {
        if let Some(carriers) = self.carriers(id) {
            // The channel is closed when nobody listens any more.
            let _ = carriers.giver.unbounded_send(order);
        }
    }

    // --- How large they may be ---------------------------------------------

    /// How large a file can be that goes through the relays of both sides:
    /// the smaller of what the two allow. `peer` is what the peer's phone
    /// said, if there is a channel or was one; a side without a relay has no
    /// say.
    pub fn relay_file_limit(&self, peer: Option<u64>) -> Option<u64> {
        let own = (self.deps.relay_file_limit)();
        own.into_iter().chain(peer).min()
    }

    /// Fails when a message has a file that is too large for the only way
    /// that there is.
    pub fn check_file_sizes(&self, id: &ConversationId, files: &[SaidFile]) -> Result<()> {
        let largest = files.iter().map(|file| file.size).max();
        match largest.zip(self.file_limit(id)) {
            Some((largest, limit)) if largest > limit => Err(too_large(limit)),
            _ => Ok(()),
        }
    }

    /// How large the files can be that go to the peer now, whichever way; `None`
    /// while there is no limit, or may be none.
    fn file_limit(&self, id: &ConversationId) -> Option<u64> {
        let (line, chat) = (self.lines.get(id)?, self.chats.get(id)?);
        let is_relayed = match line.channel() {
            Some(path) => path == Path::Relayed,
            None => chat.hides_ip(),
        };
        if !is_relayed {
            return None;
        }
        let connection = self.connections.get(id);
        let told = connection.and_then(|connection| connection.relay_file_limit());
        let relays = self.relay_file_limit(told);
        if !may_use_server(chat, None) {
            return relays;
        }
        let server = (self.deps.server_file_limit)()?;
        Some(server.max(relays.unwrap_or_default()))
    }
}

/// The file among these that is not the small version of an image.
fn own_file(files: &[SaidFile]) -> Option<SaidFile> {
    files.iter().find(|file| file.role != FileRole::Small).copied()
}

/// Notes on a file whether the peer still has to get it.
fn note(id: &FileId, waits: Option<bool>) -> Mutation {
    Mutation::SetFileNote {
        id: id.clone(),
        module: RECORD_MODULE.to_owned(),
        value: waits.map(Value::Bool),
    }
}

/// The mutations that a message with files comes with, which have to give it
/// just those that it says it has.
pub(super) fn with_notes(mut mutations: Vec<Mutation>, said: &[SaidFile]) -> Result<Vec<Mutation>> {
    let (mut roles, mut notes) = (BTreeSet::new(), Vec::new());
    for mutation in &mutations {
        if let Mutation::PutFile {
            id,
            owner: FileOwner::Message { role, .. },
        } = mutation
        {
            roles.insert(*role);
            notes.push(note(id, Some(true)));
        }
    }
    if roles != said.iter().map(|file| file.role).collect() {
        return Err(UsirError::invalid_input("a message has the files that it says it has"));
    }
    mutations.append(&mut notes);
    Ok(mutations)
}

/// A file is larger than `limit`, and nothing that there is takes that.
pub(super) fn too_large(limit: u64) -> UsirError {
    let message = "the file is too large for every way that there is now";
    UsirError::new(ErrorKind::Conflict, codes::FILE_TOO_LARGE, message).with_params(ErrorParams {
        max_bytes: i64::try_from(limit).ok(),
        ..ErrorParams::default()
    })
}
