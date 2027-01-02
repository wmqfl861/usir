// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the channels: what the syncs bring of them goes into the
//! archive, and what is missing there comes from the server when somebody
//! wants to see it. Whoever shows a channel reads the archive, and only this
//! module writes the messages of channels there
//! (`docs/adr/0033-messages-of-channels.md`).
//!
//! A channel shows its messages in the order in which the account's own
//! server has them. The archive orders messages by time, so each one gets a
//! time as its place that keeps this order (`places.rs`), and when it was
//! sent is a mark ([`MessageRecord::sent_at`]).
//!
//! Where messages are missing there is a gap, which is a message of its own
//! ([`Marks::gap`]). It keeps its ID while it gets smaller, and goes away
//! when nothing is missing any more. One before all messages stands for
//! everything that is older ([`start`]).
//!
//! [`Marks::gap`]: usir_types::archive::Marks::gap

mod arrivals;
mod echoes;
mod forget;
mod history;
mod kept;
mod keys;
mod notes;
mod outgoing;
mod places;
mod queue;
mod recalls;
mod seen;
mod stamp;
#[cfg(test)]
pub(crate) mod tests;
mod uploads;
mod work;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{OwnedRwLockWriteGuard, watch};
use usir_community::ByOperator;
use usir_community::events::{ChannelKind, parse_origin};
use usir_community::view::SinceJoinedReason;
use usir_media::Media;
use usir_types::archive::{Marks, MessageRecord, Mutation, Window};
use usir_types::matrix::{EventEncryption, RoomEvent, codes};
use usir_types::room_creation::RoomCreation;
use usir_types::server_api::ServerInfo;
use usir_types::{
    Archive, Clock, ConversationId, DeviceId, ErrorKind, EventId, MatrixGateway, MessageId, Result, Rng, RoomId,
    RoomKeyId, Timestamp, UserId, UsirError,
};

pub(crate) use self::arrivals::News;
use self::history::not_there;
pub use self::kept::KeptChannel;
use self::kept::{About, Here, Waiting};
pub use self::outgoing::MAY_BE_SENT;
use self::queue::Queue;
pub use self::seen::mark_read;
use self::stamp::Suspect;
use self::work::Work;

/// The messages of the channels that the account is in. A clone is the same.
#[derive(Clone)]
pub struct Channels {
    inner: Arc<Inner>,
}

struct Inner {
    me: UserId,
    device: DeviceId,
    matrix: Arc<dyn MatrixGateway>,
    archive: Arc<dyn Archive>,
    people: Arc<dyn People>,
    media: Media,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    /// What the account's server says about itself.
    server: watch::Receiver<Option<ServerInfo>>,
    /// Whoever changes something about the messages holds this from the first
    /// look to the end. Nobody asks the server meanwhile, or waits for the
    /// community engine to finish a step: that can be the one that waits for
    /// this ([`Channels::forget`]).
    writing: tokio::sync::Mutex<()>,
    /// The rooms of which this phone knows whether they are channels.
    rooms: Mutex<HashMap<RoomId, Option<Arc<Channel>>>>,
    /// See [`Self::asking`].
    asking: Mutex<HashMap<RoomId, Arc<tokio::sync::Mutex<()>>>>,
    /// The own messages on their way.
    queue: Queue,
    /// Whoever asks the server to take one of them has this until the archive
    /// has what came of that.
    under_way: Arc<tokio::sync::RwLock<()>>,
    /// See [`Parts::suspended`].
    suspended: bool,
    /// What a sync brought is in the archive.
    heard: watch::Sender<bool>,
}

/// A room that was created as a channel, which nobody can change later
/// ([`usir_types::room_creation`]).
struct Channel {
    /// The space of its community.
    space: RoomId,
    /// Which one of that it is.
    key: String,
    kind: ChannelKind,
    /// The account of the server that created both.
    creator: UserId,
    /// Everything in it is encrypted from the beginning.
    encrypted: bool,
}

/// What [`Channels`] works with.
pub(crate) struct Parts {
    pub(crate) matrix: Arc<dyn MatrixGateway>,
    pub(crate) archive: Arc<dyn Archive>,
    pub(crate) people: Arc<dyn People>,
    /// Takes the files of messages to the server.
    pub(crate) media: Media,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) rng: Arc<dyn Rng>,
    pub(crate) server: watch::Receiver<Option<ServerInfo>>,
    /// The operator of the account's server has suspended the account, for as
    /// long as these work: nothing that the user says goes out.
    pub(crate) suspended: bool,
}

/// The engine of the communities ([`usir_community::Engine`]).
#[async_trait]
pub(crate) trait People: Send + Sync {
    /// Has the archive keep how `people` show in the community of `space`.
    /// Messages of theirs go there right after, and are to have a name for as
    /// long as they are there.
    async fn keep(&self, space: &RoomId, people: &BTreeSet<UserId>) -> Result<()>;

    /// The server has refused something in `room` for good. Brings the account
    /// back in if the server has lost that it is there; whether that was so,
    /// and the server may take it now.
    async fn come_back(&self, room: &RoomId) -> Result<bool>;
}

/// Why there is nothing in the archive before the first message of a channel,
/// and nothing to fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// The channel begins there.
    Beginning,
    /// The server does not have it any more: messages are deleted after some
    /// time.
    Deleted,
    /// The account came into the channel there, and what is older is not for
    /// it.
    Joined(SinceJoinedReason),
}

/// How far an own message is that the server has not confirmed yet, or did not
/// delete.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    /// The message.
    pub id: MessageId,
    /// Where it is.
    pub state: OutgoingState,
}

/// See [`Outgoing`].
#[derive(Clone, Debug, PartialEq)]
pub enum OutgoingState {
    /// On its way to the server.
    Sending,
    /// It goes by itself once the server can be reached.
    Waiting,
    /// It did not go, and does not before [`Channels::send_again`]; but one
    /// that waits because the account is suspended (`M_USER_SUSPENDED`), or
    /// for space on the phone (`USIR_ARCHIVE_STORAGE_FULL`), goes by itself
    /// after that.
    Failed(UsirError),
    /// It came with a backup in which it had not gone yet: it goes with
    /// [`Channels::send_again`] if the user wants that.
    FromBackup,
    /// The server has it, and did not delete it when the user took it back
    /// ([`Channels::recall`]). So it stands as before, for everyone.
    NotRecalled(UsirError),
}

impl Channels {
    /// Those of the account `me` on the phone `device`.
    pub(crate) fn new(parts: Parts, me: UserId, device: DeviceId) -> Self {
        let Parts {
            matrix,
            archive,
            people,
            media,
            clock,
            rng,
            server,
            suspended,
        } = parts;
        let inner = Inner {
            me,
            device,
            matrix,
            archive,
            people,
            media,
            clock,
            rng,
            server,
            writing: tokio::sync::Mutex::default(),
            rooms: Mutex::default(),
            asking: Mutex::default(),
            queue: Queue::default(),
            under_way: Arc::default(),
            suspended,
            heard: watch::Sender::default(),
        };
        Self { inner: Arc::new(inner) }
    }

    /// Whether this device has not taken in its first sync yet. That one
    /// brings all rooms of the account, and nobody needs to be told of what is
    /// in them.
    pub(crate) async fn is_new(&self) -> Result<bool> {
        let begun = kept::has_begun(&*self.inner.archive, &self.inner.device).await?;
        Ok(!begun)
    }

    /// This device has taken in its first sync.
    pub(crate) async fn has_begun(&self) -> Result<()> {
        let begun = kept::begun(&self.inner.device)?;
        self.inner.archive.commit(vec![begun]).await?;
        Ok(())
    }

    /// Takes in what a sync brings of a room, if that is a channel; it can
    /// come more than once. `is_first` says that it is the first sync of this
    /// device ([`Self::is_new`]).
    pub(crate) async fn take(&self, news: &News<'_>, is_first: bool) -> Result<()> {
        self.inner.take(news, is_first).await
    }

    /// Has lines between the messages of `room` say what the operator of its
    /// community's server has `done` ([`TimelineNote::Members`]). They can be
    /// told of more than once. Nothing says what was done before this phone
    /// was there, and nothing is written for a channel of which the archive
    /// has nothing.
    ///
    /// [`TimelineNote::Members`]: usir_types::archive::TimelineNote::Members
    pub(crate) async fn note(&self, room: &RoomId, done: &[ByOperator]) -> Result<()> {
        self.inner.note(room, done).await
    }

    /// What a sync has brought is taken in: if the server has a message of
    /// which nobody knew whether it had gone, its event has probably come.
    pub(crate) fn has_heard(&self) {
        self.inner
            .heard
            .send_if_modified(|heard| !std::mem::replace(heard, true));
    }

    /// The keys that messages wait for, each with its room.
    pub(crate) async fn waiting(&self) -> Result<Vec<(RoomId, RoomKeyId)>> {
        let waiting = Waiting::all(&*self.inner.archive).await?;
        let keys: BTreeSet<_> = waiting.into_iter().map(|waiting| (waiting.room, waiting.key)).collect();
        Ok(keys.into_iter().collect())
    }

    /// Looks at the messages of `room` again that wait for `key`, which has
    /// come or says more by now.
    pub(crate) async fn open(&self, room: &RoomId, key: &RoomKeyId) -> Result<()> {
        self.inner.open(room, key).await
    }

    /// Asks the server for what comes before the first message of a channel.
    /// Afterwards the archive has some of it, or [`start`] says why there is
    /// none; when neither is so, there was nothing to show among what came,
    /// and the next call goes on from there.
    ///
    /// Fails when the server cannot be reached, and with `Forbidden` or
    /// `NotFound` when the account is not in the channel any more.
    pub async fn fetch_older(&self, room: &RoomId) -> Result<()> {
        let id = ConversationId::of_channel(room);
        let first = first_of(&*self.inner.archive, &id).await?;
        match first.filter(|first| first.marks().gap.is_some()) {
            Some(gap) => self.inner.fill(room, &gap.id).await,
            None => Ok(()),
        }
    }

    /// Asks the server for the latest of what is missing at `gap`, up to 100
    /// messages. Afterwards they are in the archive, right after the gap,
    /// which is not there any more when that was all.
    ///
    /// Does nothing for a gap that is not there. Fails as
    /// [`Self::fetch_older`] does, and with
    /// [`GAP_REFUSED`](usir_types::matrix::codes::GAP_REFUSED) when the server
    /// does not have it any more; then it stays.
    pub async fn fill_gap(&self, room: &RoomId, gap: &MessageId) -> Result<()> {
        self.inner.fill(room, gap).await
    }

    /// The message that is `event`, for whoever goes there: when the archive
    /// does not have it, asks the server for everything from there on up to
    /// what the archive has next. `None` when it was deleted, or the server
    /// does not show it to this account.
    ///
    /// The server may not have it yet: what is from before it had anybody in
    /// the channel, or from a time when it could not be reached, it gets from
    /// the others only when somebody asks for what is missing. So this does,
    /// from the latest gap on, and gives up after some requests.
    pub async fn fetch(&self, room: &RoomId, event: &EventId) -> Result<Option<MessageRecord>> {
        self.inner.fetch(room, event).await
    }

    /// The message that is `event`, for whoever only quotes it: from the
    /// archive, or else from the server, and then it does not go into the
    /// archive. `None` as for [`Self::fetch`], and when the server does not have
    /// it yet.
    pub async fn message(&self, room: &RoomId, event: &EventId) -> Result<Option<MessageRecord>> {
        self.inner.message(room, event).await
    }

    /// The place in the channel `room` from which on this device is there:
    /// whoever sends something after it gives the key to this one as well, once
    /// they have heard of it. Another login starts anew, also on the same phone.
    /// `None` while this one has not heard of the channel from the server.
    pub async fn there_since(&self, room: &RoomId) -> Result<Option<Timestamp>> {
        let here = Here::read(&*self.inner.archive, room, &self.inner.device).await?;
        Ok(here.map(|here| here.since))
    }

    /// The user has seen `message` and everything before it. The unread count
    /// in the archive has only those after it from now on
    /// ([`counts_as_unread`]). Does nothing when they have seen it before.
    ///
    /// Fails with `NotFound` when the archive does not have the message.
    pub async fn mark_read(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        self.inner.mark_read(room, message).await
    }

    /// Sends a message with `content` as an `m.room.message` has it, with all
    /// fields but those that this module adds. It is in the archive when this
    /// returns, and goes out by itself, now or later, also after a restart of
    /// the app. Its ID stays; the archive has the event with it once the
    /// server has confirmed the message.
    ///
    /// Fails with `InvalidInput` when the content does not say of what kind
    /// the message is, has more than 40 KiB of JSON, or cannot be stored or
    /// encrypted as it is, with `NotFound` when this phone does not know the
    /// channel, and with `M_USER_SUSPENDED` while the account is suspended.
    pub async fn send(&self, room: &RoomId, content: Value) -> Result<MessageId> {
        self.send_with(room, content, |_| Vec::new()).await
    }

    /// Sends a message as [`Self::send`] does, with the files that `files`
    /// gives to the message with this ID ([`usir_media::TakenIn`]): the
    /// archive gets both at once, or nothing.
    ///
    /// The files go to the server first, and what the user writes meanwhile
    /// does not wait for that. `content` need not say where they are.
    pub async fn send_with(
        &self,
        room: &RoomId,
        content: Value,
        files: impl FnOnce(&MessageId) -> Vec<Mutation>,
    ) -> Result<MessageId> {
        self.inner.send(room, content, files).await
    }

    /// Sends an own message again that did not go, or that came with a backup
    /// before it had gone. It is the last one then. Does nothing for one that
    /// went, or that is on its way.
    ///
    /// Fails with `NotFound` when the archive does not have the message, and
    /// with `M_USER_SUSPENDED` while the account is suspended.
    pub async fn send_again(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        self.inner.send_again(room, message).await
    }

    /// Takes an own message back: at once on this phone, and on the others
    /// and the servers as soon as they can be reached, also after a restart of
    /// the app and while the account is suspended. One that never went out goes
    /// away, and so does one, once that is known, of which the server had never
    /// got anything. When the server refuses to delete a message, that stands
    /// again ([`OutgoingState::NotRecalled`]).
    ///
    /// Fails with `NotFound` when the archive does not have the message.
    pub async fn recall(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        self.inner.recall(room, message).await
    }

    /// Deletes a message for everyone, as the owner or an admin. Waits for the
    /// server; the phones of the others hear of it as soon as they can be
    /// reached. A message of the user is taken back instead
    /// ([`Self::recall`]).
    ///
    /// Fails with `NotFound` when the archive does not have the message, or no
    /// server does, with `M_USER_SUSPENDED` while the account is suspended, and
    /// with `Forbidden` when the server does not let the user.
    pub async fn delete(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        self.inner.delete(room, message).await
    }

    /// How far the own messages of a channel are that the server has not
    /// confirmed, or did not delete: all of them first, and again whenever that
    /// changes. One that is not among them is sent, or taken back.
    pub fn outgoing(&self, room: &RoomId) -> BoxStream<'static, Vec<Outgoing>> {
        self.inner.clone().outgoing(room.clone())
    }

    /// How far the own `message` of a channel is, as the archive has it;
    /// `None` when the server has it, or the user has taken it back. For
    /// whoever shows a message, and has had the first of [`Self::outgoing`].
    pub fn state_of(&self, room: &RoomId, message: &MessageRecord) -> Option<OutgoingState> {
        self.inner.state_of(room, message)
    }

    /// Sends the messages that wait, unless the account is suspended, and
    /// deletes those that were taken back, for as long as somebody polls this.
    /// After an attempt that failed, the next one in that channel waits for
    /// what `pause` gives for what `look` saw when the attempt began, for the
    /// error, and for how many failed in a row.
    pub(crate) async fn keep_sending<T, F>(&self, look: impl Fn() -> T, pause: impl Fn(T, UsirError, u32) -> F)
    where
        F: Future<Output = ()>,
    {
        self.inner.keep_sending(look, pause).await;
    }

    /// Lets no other message go, for as long as the caller keeps what this
    /// gives, and waits until the server has answered for those that are under
    /// way. Only this login can ask what has become of them.
    pub(crate) async fn stop_sending(&self) -> OwnedRwLockWriteGuard<()> {
        self.inner.stop_sending().await
    }
}

impl Inner {
    fn rooms(&self) -> MutexGuard<'_, HashMap<RoomId, Option<Arc<Channel>>>> {
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The channel that `room` is. `None` for another room, and as long as
    /// this phone cannot tell.
    async fn channel(&self, room: &RoomId) -> Result<Option<Arc<Channel>>> {
        if let Some(known) = self.rooms().get(room) {
            return Ok(known.clone());
        }
        let Some(creation) = self.creation(room).await? else {
            return Ok(None);
        };
        let mut channel = creation.and_then(created_as);
        if let Some(created) = &channel {
            let Some(space) = self.creation(&created.space).await? else {
                return Ok(None);
            };
            let is_its_space = space.is_some_and(|space| {
                let origin = parse_origin(&space.content);
                space.creator == created.creator && origin.is_none_or(|origin| origin.channel.is_none())
            });
            channel = channel.filter(|_| is_its_space);
        }
        let channel = channel.map(Arc::new);
        self.rooms().insert(room.clone(), channel.clone());
        Ok(channel)
    }

    /// The lock for whoever asks the server for what is missing in `room`. They
    /// hold it until the archive has that.
    fn asking(&self, room: &RoomId) -> Arc<tokio::sync::Mutex<()>> {
        let mut asking = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
        asking.entry(room.clone()).or_default().clone()
    }

    /// How `room` was created: `Some(None)` when nothing proves that, `None`
    /// as long as this phone does not know.
    async fn creation(&self, room: &RoomId) -> Result<Option<Option<RoomCreation>>> {
        match self.matrix.room_creation(room).await {
            Ok(creation) => Ok(creation.map(Some)),
            Err(e) if e.code == codes::ROOM_CREATION_UNPROVEN => Ok(Some(None)),
            Err(e) => Err(e),
        }
    }

    /// See [`Channels::message`].
    async fn message(&self, room: &RoomId, event: &EventId) -> Result<Option<MessageRecord>> {
        let id = ConversationId::of_channel(room);
        let here = self.archive.message_of_event(&id, event).await?;
        if here.is_some() {
            return Ok(here);
        }
        let (Some(channel), Some(event)) = (self.channel(room).await?, self.event(room, event).await?) else {
            return Ok(None);
        };
        let mut work = Work::on(self, room, Some(channel)).await?;
        work.look_around().await?;
        Ok(work.record(&event, event.origin_server_ts).map(|(record, _)| record))
    }

    /// See [`Channels::mark_read`].
    async fn mark_read(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let _writing = self.writing.lock().await;
        let id = ConversationId::of_channel(room);
        let message = self.archive.message(&id, message).await?;
        let message = message.ok_or_else(|| UsirError::not_found("no such message"))?;
        let mut work = Work::on(self, room, None).await?;
        work.has_seen(message).await?;
        work.finish().await
    }
}

/// The channel that `creation` says a room is.
fn created_as(creation: RoomCreation) -> Option<Channel> {
    let origin = parse_origin(&creation.content)?;
    let marker = origin.channel?;
    Some(Channel {
        space: marker.space_id,
        key: marker.key,
        kind: marker.kind,
        creator: creation.creator,
        encrypted: origin.encrypted,
    })
}

/// Why there is nothing before the first message that `archive` has of the
/// channel `room`; `None` while the server may have more
/// ([`Channels::fetch_older`]).
pub async fn start(archive: &dyn Archive, room: &RoomId) -> Result<Option<Start>> {
    let id = ConversationId::of_channel(room);
    let Some(conversation) = archive.conversation(&id).await? else {
        return Ok(None);
    };
    let first = first_of(archive, &id).await?;
    if first.is_some_and(|first| first.marks().gap.is_some()) {
        return Ok(None);
    }
    // One that came with a backup may have none.
    let start = About::of(&conversation).start;
    Ok(start.or(Some(Start::Deleted)))
}

/// The place in the channel `room` up to which the user has seen everything.
/// Of what is after that, the messages that [`counts_as_unread`] has are new to
/// them. `None` while the phone has not heard of the channel from the server.
pub async fn read_up_to(archive: &dyn Archive, room: &RoomId) -> Result<Option<Timestamp>> {
    let conversation = archive.conversation(&ConversationId::of_channel(room)).await?;
    Ok(conversation.and_then(|conversation| About::of(&conversation).read))
}

/// The first message that `archive` has of a conversation.
async fn first_of(archive: &dyn Archive, conversation: &ConversationId) -> Result<Option<MessageRecord>> {
    let first = Window::Since {
        position: Timestamp::from_millis(i64::MIN),
        limit: 1,
    };
    Ok(messages(archive, conversation, first).await?.into_iter().next())
}

/// The messages in `window`; none when the archive does not have the
/// conversation, or not the anchor any more.
async fn messages(archive: &dyn Archive, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
    match archive.messages(conversation, window).await {
        Err(e) if e.kind == ErrorKind::NotFound => Ok(Vec::new()),
        messages => messages,
    }
}

/// Whether `event`, a message in a channel, is a copy of one that `archive`
/// has as another event, or that was taken back there. A server that has seen
/// an encrypted message can send it around again, and it opens again. For
/// whoever reads an event by themselves, such as for a notification: what goes
/// into the archive has been through this.
///
/// `false` also when nobody can tell, as for a message without a number, or of
/// which this phone never had the first one.
pub async fn is_copy(archive: &dyn Archive, event: &RoomEvent) -> Result<bool> {
    let EventEncryption::Decrypted { room_key, .. } = &event.encryption else {
        return Ok(false);
    };
    let Some(stamp) = stamp::stamp(room_key, &event.content) else {
        return Ok(false);
    };
    let mut message = MessageRecord {
        conversation: ConversationId::of_channel(&event.room_id),
        id: MessageId::of_event(&event.event_id),
        sender: event.sender.clone(),
        timestamp: event.origin_server_ts,
        event_id: Some(event.event_id.clone()),
        content: event.content.clone(),
    };
    message.remove_marks();
    let marked = message.set_marks(&Marks {
        stamp: Some(stamp),
        ..Marks::default()
    });
    debug_assert!(marked, "what has a number is an object");
    match Suspect::of(&message) {
        Some(suspect) => suspect.is_copy_in(archive).await,
        None => Ok(false),
    }
}

/// Whether the unread count of a channel has `message` for the account `me`,
/// as long as the user has not seen it: every one of somebody else that was
/// not taken back, also when this phone cannot read it. Lines between the
/// messages and gaps do not count.
pub fn counts_as_unread(message: &MessageRecord, me: &UserId) -> bool {
    let is_line = message.is_note() || message.marks().gap.is_some();
    message.sender != *me && !is_line && message.recalled_by().is_none()
}
