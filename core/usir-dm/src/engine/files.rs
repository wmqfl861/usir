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
//! What carries them, [`Giver`] and [`Taker`], works apart from the state of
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
use usir_types::content::{SaidFile, files_of, has_place};
use usir_types::{ConversationId, ErrorKind, FileId, MessageId, Result, Transport, UsirError};

use super::giving::{self, Giver, Order};
use super::slow::Beside;
use super::state::{Core, Entry, Kept};
use super::taking::{Fate, News, Orders, Taker, Wanted};
use crate::chat::ChatState;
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
    pub chat: ConversationId,
    pub message: MessageId,
    /// Its own file comes, and not only the small version of its image.
    pub whole: bool,
    /// The files that are not here, and may still come.
    #[serde(skip)]
    pub open: Vec<SaidFile>,
    /// Why none comes on the channel that there is.
    #[serde(skip)]
    pub hitch: Option<Hitch>,
    /// Its own file takes long there: so many bytes arrive in a second.
    #[serde(skip)]
    pub slow: Option<u64>,
    /// The peer's phone does not give its own file any more, on no channel.
    #[serde(skip)]
    pub gone: bool,
    /// The server may have its own file: the message says where, and nobody
    /// has tried in vain.
    #[serde(skip)]
    pub on_server: bool,
    /// Why it did not come from there, when it may another time.
    #[serde(skip)]
    pub failed: Option<UsirError>,
    /// What became of its own file, when that does not come.
    #[serde(skip)]
    pub lost: Option<FileState>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hitch {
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
    /// Neither the peer's phone nor a server has it any more.
    Gone,
}

/// What carries the files over one channel.
pub(super) struct Carriers {
    giver: mpsc::UnboundedSender<Order>,
    taker: mpsc::UnboundedSender<Orders>,
    /// What `taker` heard last.
    orders: Orders,
    /// The messages of this side whose files wait for the peer to ask for
    /// them, as its phone said.
    left: BTreeSet<MessageId>,
    /// Those whose files this phone could not give. The peer's phone does
    /// without them for that reason.
    refused: BTreeSet<MessageId>,
    pub beside: Beside,
}

impl Carriers {
    /// Whether the file of a message of this side waits for the peer.
    pub fn is_left(&self, message: &MessageId) -> bool {
        self.left.contains(message)
    }
}

/// One of the messages with files.
pub(super) type Key = (ConversationId, MessageId);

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
    pub fn new((chat, message): &Key, whole: bool, open: Vec<SaidFile>) -> Self {
        Self {
            chat: chat.clone(),
            message: message.clone(),
            whole,
            open,
            hitch: None,
            slow: None,
            gone: false,
            on_server: false,
            failed: None,
            lost: None,
        }
    }

    pub fn key(&self) -> Key {
        (self.chat.clone(), self.message.clone())
    }

    /// Its own file, when that is to come.
    pub fn own_file(&self) -> Option<SaidFile> {
        own_file(&self.open).filter(|_| self.whole)
    }

    /// How many bytes that has.
    pub fn own_size(&self) -> u64 {
        self.own_file().map_or(0, |file| file.size)
    }

    /// The files that the peer's phone is to give.
    pub fn for_peer(&self) -> impl Iterator<Item = &SaidFile> {
        let is_to_come = |file: &&SaidFile| file.role == FileRole::Small || (self.whole && !self.gone);
        self.open.iter().filter(is_to_come)
    }

    /// Whether this phone could not take what came.
    pub fn has_failed(&self) -> bool {
        matches!(self.hitch, Some(Hitch::Failed(_)))
    }

    /// Whether something is left to come, now or when the user asks for it.
    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// Whether its own file waits for the user to ask for it.
    fn waits_for_user(&self) -> bool {
        !self.whole && own_file(&self.open).is_some()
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
            let gone = !message.as_ref().is_some_and(|message| self.peer_gives(&key.0, message));
            let content = message.map(|message| message.content).unwrap_or_default();
            // Nothing comes by itself from the server of an account that the
            // user blocked.
            let on_server = has_place(&content) && !self.is_blocked(&key.0);
            let open = match gone && !on_server {
                true => Vec::new(),
                false => self.lacks(&key, &content).await?,
            };
            self.wants.insert(key.clone(), Want { open, gone, ..want });
            match on_server {
                true => self.server_has(&key),
                false => self.see_whether_all_is_here(&key),
            }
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
            if let FileOwner::Message { conversation, id, .. } = file.owner {
                let key = (conversation, id);
                if !not_given.contains(&key) && !self.is_to_come(&key) {
                    self.unsaved.insert(Kept::Given(key.0, key.1));
                }
            }
        }
        Ok(())
    }

    /// Whether files may still come in a chat.
    fn may_come(&self, id: &ConversationId) -> bool {
        self.chats.get(id).is_some_and(|chat| chat.state == ChatState::Active)
    }

    /// Whether the peer's phone gives the files of a message: those of the
    /// peer's own, while the two are in the chat.
    pub fn peer_gives(&self, id: &ConversationId, message: &MessageRecord) -> bool {
        message.sender != self.me && self.may_come(id)
    }

    /// The files of a message that the archive has, or some of.
    async fn files_in(&self, (id, message): &Key) -> Result<Vec<FileRecord>> {
        self.deps.archive.files_of(id, slice::from_ref(message)).await
    }

    /// The files that a message says it has and that are not here.
    pub async fn lacks(&self, key: &Key, content: &Value) -> Result<Vec<SaidFile>> {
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

    /// A message has come without the files in `open`. When they are also
    /// `on_server`, the archive knows where.
    pub fn want(&mut self, id: &ConversationId, message: &MessageId, open: Vec<SaidFile>, on_server: bool) {
        let key = (id.clone(), message.clone());
        let is_known = self.wants.get(&key).is_some_and(|want| want.lost.is_none());
        if is_known || !self.waits_for_files(&key) {
            return;
        }
        let whole = own_file(&open).is_none_or(|file| self.comes_by_itself(id, file.size));
        self.wants.insert(key.clone(), Want::new(&key, whole, open));
        self.unsaved.insert(Kept::Want(key.0.clone(), key.1.clone()));
        if on_server {
            self.server_has(&key);
        }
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
        let waits_for_user = |want: &&Want| want.waits_for_user() && want.for_peer().next().is_none();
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

    pub fn see_whether_all_is_here(&mut self, key: &Key) {
        let Some(want) = self.wants.get(key).filter(|want| !want.is_open()) else {
            return;
        };
        if want.lost.is_none() {
            self.wants.remove(key);
        }
        self.no_more_to_come(key);
    }

    pub fn wants_of(&self, id: &ConversationId) -> impl Iterator<Item = &Want> {
        let wants = self.wants.range((id.clone(), MessageId::new(""))..);
        wants.map(|(_, want)| want).take_while(move |want| want.chat == *id)
    }

    /// The files of a message that the peer's phone is to give as things are:
    /// not one that is just coming from the server, unless it does so beside
    /// the channel.
    fn asks_peer_for<'a>(&'a self, want: &'a Want) -> impl Iterator<Item = &'a SaidFile> {
        let is_beside = want.slow.is_some() && self.carriers_of(&want.chat).is_some();
        let is_fetched = self.is_fetched(want) && !is_beside;
        let files = want.for_peer();
        files.filter(move |file| !is_fetched || file.role == FileRole::Small)
    }

    /// Whether files of a chat wait for a channel.
    pub fn waits_for_giver(&self, id: &ConversationId) -> bool {
        let waits = |want: &Want| !want.has_failed() && self.asks_peer_for(want).next().is_some();
        self.wants_of(id).any(waits)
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
            (want.hitch, want.slow) = (None, None);
        }
        let (giver, give) = mpsc::unbounded();
        let (taker, take) = mpsc::unbounded();
        let giving = Giver {
            chat: id.clone(),
            messages: messages.clone(),
            clock: self.clock(),
            news: self.news.clone(),
            moving: self.moving.clone(),
        };
        self.loose_ends.push(giving.run(files.clone(), give).map(|()| None));
        let taking = Taker {
            archive: self.deps.archive.clone(),
            clock: self.clock(),
            chat: id.clone(),
            messages: messages.clone(),
            news: self.news.clone(),
            moving: self.moving.clone(),
        };
        let turn = self.turns.entry(id.clone()).or_default().clone();
        self.loose_ends.push(taking.run(files, take, turn).map(|()| None));
        Carriers {
            giver,
            taker,
            orders: Orders::default(),
            left: BTreeSet::new(),
            refused: BTreeSet::new(),
            beside: Beside::default(),
        }
    }

    /// Says on every channel which files are to come there. The archive has
    /// their messages by now.
    pub fn order_files(&mut self) {
        for id in self.connections.keys().cloned().collect::<Vec<_>>() {
            let orders = self.orders(&id);
            if let Some(carriers) = self.carriers(&id).filter(|carriers| carriers.orders != orders) {
                // One that has ended says so by itself.
                let _ = carriers.taker.unbounded_send(orders.clone());
                carriers.orders = orders;
            }
        }
    }

    /// What is to come on the channel of a chat, and what waits for the user.
    fn orders(&self, id: &ConversationId) -> Orders {
        let mut orders = Orders::default();
        for want in self.wants_of(id) {
            let message = &want.message;
            if want.waits_for_user() {
                orders.left.insert(message.clone());
            }
            if want.hitch.is_none() {
                let files = self.asks_peer_for(want).filter(|file| self.takes(id, file.size));
                orders.wanted.extend(files.map(|file| Wanted {
                    message: message.clone(),
                    file: *file,
                }));
            }
        }
        orders
    }

    /// Whether the own file of a message is to come.
    fn is_to_come(&self, key: &Key) -> bool {
        self.wants.get(key).is_some_and(|want| want.own_file().is_some())
    }

    /// Has the user's clearing leave what is here of a message whose own file
    /// is to come, or no longer.
    pub async fn note_coming(&self, key: &Key) -> Result<Vec<Mutation>> {
        // It leaves what the peer has yet to get, too: also what the user has
        // just had come back on a new phone.
        let is_to_give = self.lines.get(&key.0).is_some_and(|line| line.has_files(&key.1));
        self.note_all(key, is_to_give || self.is_to_come(key)).await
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

    /// Something happened to a file on a channel.
    pub fn on_file(&mut self, news: News) {
        match news {
            News::Settled(id, wanted, fate) => self.has_come(id, wanted, fate),
            News::Slow(slow) => self.on_slow(slow),
        }
    }

    /// Something became of a file that was to come in a chat.
    fn has_come(&mut self, id: ConversationId, Wanted { message, file }: Wanted, fate: Fate) {
        let (key, part) = ((id, message), part_of(file.role));
        // It may be about another one, which the message had when nobody
        // vouched for it.
        let Some(want) = self.wants.get_mut(&key).filter(|want| want.open.contains(&file)) else {
            return;
        };
        match fate {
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
    pub fn is_settled(&mut self, key: &Key, part: FilePart, lost: Option<FileState>) {
        if part == FilePart::Whole {
            self.stop_fetching(key);
        }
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
        self.stop_fetching(&key);
        if self.wants.remove(&key).is_some() {
            self.unsaved.insert(Kept::Want(key.0, key.1));
        }
    }

    /// The user deletes a chat.
    pub fn forget_files(&mut self, id: &ConversationId) {
        for (_, message) in self.wants_of(id).map(Want::key).collect::<Vec<_>>() {
            self.forget_want(id, &message);
        }
        self.no_more_files(id);
    }

    /// Nothing goes in a chat any more, in either direction. What the user
    /// asked for still comes from the server, if that has it.
    pub fn no_more_files(&mut self, id: &ConversationId) {
        for (_, message) in self.wants_of(id).map(Want::key).collect::<Vec<_>>() {
            let want = self.wants.get_mut(&(id.clone(), message.clone()));
            match want.filter(|want| want.whole && want.on_server) {
                Some(want) => want.gone = true,
                None => self.forget_want(id, &message),
            }
        }
        let given = self.not_given().into_iter().filter(|(chat, _)| chat == id);
        self.unsaved
            .extend(given.map(|(chat, message)| Kept::Given(chat, message)));
    }

    // --- What the user says ------------------------------------------------

    /// The user asks for the file of a message.
    pub async fn download(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        self.chat(id)?;
        let key = (id.clone(), message.clone());
        let record = self.message(id, message).await?;
        let record = record.filter(|record| own_file(&files_of(&record.content)).is_some());
        let Some(record) = record else {
            return Err(UsirError::not_found("no message with a file"));
        };
        let open = self.lacks(&key, &record.content).await?;
        if own_file(&open).is_none() {
            return Ok(());
        }
        let mut want = Want::new(&key, true, open);
        want.gone = !self.peer_gives(id, &record);
        // Nobody says it again.
        want.slow = self.wants.get(&key).and_then(|before| before.slow);
        let on_server = has_place(&record.content);
        if want.gone && !on_server {
            want.open.clear();
            want.lost = Some(FileState::Gone);
        }
        self.wants.insert(key.clone(), want);
        self.unsaved.insert(Kept::Want(id.clone(), message.clone()));
        if on_server {
            self.server_has(&key);
        }
        Ok(())
    }

    /// The user does without the file of a message for now. What is here of
    /// it stays.
    pub fn cancel_download(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        self.chat(id)?;
        let key = (id.clone(), message.clone());
        self.stop_fetching(&key);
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
            let file = want.own_file()?;
            let on_channel = want.hitch.is_none() && !want.gone && self.takes(id, file.size);
            Some(match (&want.hitch, &want.failed) {
                (Some(Hitch::Failed(error)), _) => FileState::Failed(error.clone()),
                _ if on_channel || want.on_server => FileState::Coming,
                (_, Some(error)) => FileState::Failed(error.clone()),
                (_, None) => FileState::Paused,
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

    /// Has the user's clearing leave the files of a message, or take them.
    pub async fn note_all(&self, key: &Key, stay: bool) -> Result<Vec<Mutation>> {
        let files = self.files_in(key).await?;
        Ok(files.iter().map(|file| note(&file.id, stay.then_some(true))).collect())
    }

    /// The peer asks for a file.
    pub async fn on_file_get(&mut self, id: &ConversationId, get: FileGet) {
        let which = (MessageId::new(get.message_id.clone()), get.part());
        let given = self.to_give(id, &which).await;
        let is_awaited = self.is_awaited(id, &which);
        if let Some(carriers) = self.carriers(id).filter(|_| is_awaited) {
            carriers.left.remove(&which.0);
            match given {
                Ok(_) => carriers.refused.remove(&which.0),
                Err(_) => carriers.refused.insert(which.0.clone()),
            };
        }
        match given {
            Ok(reader) => self.order(id, Order::Send(which, reader, get.offset)),
            Err(gone) => {
                let (message_id, part) = (get.message_id, get.part);
                self.send_frame(id, Body::FileStop(FileStop { message_id, part, gone }));
            }
        }
    }

    /// Whether a message of this side waits for the peer to get this file, which
    /// is not the small version of an image. The peer can name anything.
    fn is_awaited(&self, id: &ConversationId, (message, part): &giving::Which) -> bool {
        *part == FilePart::Whole && self.lines.get(id).is_some_and(|line| line.has_files(message))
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

    /// One side does without a file on this channel: the one that is to get
    /// it, until its user asks for it, or the one that has the message.
    pub async fn on_file_stop(&mut self, id: &ConversationId, stop: FileStop) {
        let (key, part) = ((id.clone(), MessageId::new(stop.message_id.clone())), stop.part());
        let which = (key.1.clone(), part);
        let is_awaited = self.is_awaited(id, &which);
        self.order(id, Order::Stop(which));
        if let Some(carriers) = self.carriers(id).filter(|_| is_awaited)
            && !carriers.refused.contains(&key.1)
        {
            carriers.left.insert(key.1.clone());
            // The server need not get it for now either.
            self.deliver(id, |line, _| line.go_beside(&key.1, false));
        }
        let waits = |want: &&mut Want| want.open.iter().any(|file| part_of(file.role) == part);
        let Some(want) = self.wants.get_mut(&key).filter(waits) else {
            return;
        };
        if !stop.gone {
            want.hitch = Some(Hitch::Refused);
            return;
        }
        // The server may still have it.
        let is_settled = part == FilePart::Small || !(want.on_server || want.failed.is_some());
        want.gone |= part == FilePart::Whole;
        // Nobody can do anything with a part of it.
        let files = self.files_in(&key).await.unwrap_or_default().into_iter();
        let parts = files.filter(|file| file.size.is_none() && part_in(file) == Some(part));
        self.write(id, parts.map(|file| Mutation::DeleteFile { id: file.id }));
        if is_settled {
            self.is_settled(&key, part, Some(FileState::Gone));
        } else {
            // Whatever the server does, the peer's phone has nothing to keep.
            self.no_more_to_come(&key);
        }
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
}

/// The file among these that is not the small version of an image.
fn own_file(files: &[SaidFile]) -> Option<SaidFile> {
    files.iter().find(|file| file.role != FileRole::Small).copied()
}

/// Notes on a file whether the peer still has to get it, or this phone the rest
/// of it.
pub(super) fn note(id: &FileId, waits: Option<bool>) -> Mutation {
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
