// SPDX-License-Identifier: AGPL-3.0-only

//! The engine of direct chats: requests and consent, the registration of the
//! peer ("a direct chat has only two people"), the messages that go through
//! the server, and the delivery settings.
//!
//! [`Engine`] is the handle that the app's calls go through; [`Runner`] owns
//! the state and does the work, one input at a time: calls, sync items (C2),
//! identity events, and the outcomes of the network steps it started. Steps
//! that need the network never hold up the others, and go on while it waits
//! for something itself. Everything the user decided is in the archive before
//! the network hears of it, and what is still owed to the network is tried
//! until it goes through, after a restart too.
//!
//! The rules:
//!
//! - A chat starts with a room that has the shape every U社 server requires,
//!   and with an encrypted request to each device of the peer that the peer's
//!   identity vouches for. The room is only an invitation; the request says
//!   who asks. When the peer changes phones before it answers, the new phone
//!   gets the request as well, and when this account does, its new phone
//!   sends the request again.
//! - An incoming request shows only when both halves are here: the
//!   invitation to a room that the inviting account created, and the request
//!   for that room from the same account, encrypted by a device that its
//!   identity vouches for. A device counts by its key: a server can make one
//!   up under the ID of a real one. They come in any order and the server
//!   sends each only once, so the archive keeps a half that waits. A newer
//!   request of an account replaces its older one.
//! - A request through the member list of a community names it. It shows with
//!   that name when both accounts are in the community, and without it
//!   otherwise. The user can turn such requests off
//!   ([`COMMUNITY_REQUESTS`]): this phone then declines those from members
//!   by itself, and does not answer the others.
//! - A room that another account created, that a community uses, or that
//!   somebody else is in never becomes a chat, whatever the server says, and
//!   is not left either. A chat that is registered stays one, whatever the
//!   server says about its room later.
//! - Only the user accepts, on this phone. A server that says this account
//!   joined a room changes nothing.
//! - Before the user answers, an account that asks does not learn when this
//!   phone is online. Whatever it or its server does, the phone looks nothing
//!   up and leaves no room; that of a request which a newer one replaced is
//!   left with the answer. Only two things may show: the check of who sent a
//!   request, and one that fails is not repeated for long; and a request
//!   that this phone declines by itself, for few accounts and once for each
//!   within a day.
//! - The peer is registered with its master key when this phone sends or gets
//!   the request, and the key rule of the room follows the registration, so
//!   that room keys go to the registered peer alone. A peer record, sealed,
//!   keeps a copy on the server. When the peer's identity changes, the
//!   registration stays until the user confirms the new one. It outlives the
//!   chats: an account that comes back with another identity shows as such,
//!   and so does one that the user met or confirmed before the first chat.
//! - A peer that changes its identity key has a declaration that does not fit
//!   its new master key for some seconds. The chat says that the peer is
//!   updating and sends nothing, and this phone looks again a few times; only
//!   what still does not fit a minute later is a warning.
//! - An account that the user blocked gets no answer and its requests do not
//!   show. Nothing it writes shows, and it gets no receipt. A block is per
//!   account and outlives the chats. The server of this account knows whom it
//!   blocks as well, as its ignore list: it lets through nothing that they
//!   write, and the account's next phone blocks them from its first sync on.
//!   Once the user unblocks a peer and the server knows, this phone gets from
//!   there what the peer wrote meanwhile.
//! - What a message is numbered and when it goes again is up to the
//!   [`Delivery`](crate::delivery::Delivery) of its chat. Messages go
//!   through the server only while both sides allow it: one side that says
//!   "never through the server" keeps both off it, and so does a peer whose
//!   settings this phone does not know yet, or for whom a device told other
//!   ones that the phone could not place and has not looked for. When only
//!   this side says so, the user can make an exception for a message. What
//!   may not go waits, and [`Engine::progress`] says for what. The receipt
//!   for what came through the server goes there all the same.
//! - A message, a receipt or settings are the peer's when they come from a
//!   device that its registered identity vouches for, by the key of the
//!   device. What another identity wrote waits until the user confirms that
//!   identity. What does not open yet, or comes from a device that this phone
//!   cannot place, is looked at again for as long as the server keeps it.
//! - What a sync left out, because this phone was away for long, it gets from
//!   the server page by page, the latest first. The receipt waits meanwhile,
//!   as the peer sends again what it does not name. What the server has not
//!   or what does not open in time comes that way.
//! - The settings go to the peer's phone in encrypted to-device messages and
//!   with the request, never into a room or into account data. Each side also
//!   says which version of the other's settings it has, so a phone that went
//!   back to an older backup is told again. Of an account that the user
//!   blocked, this phone notes the settings and nothing else.
//! - A new phone starts with what the backup says about the rooms. The first
//!   sync brings those that the account is still in, so once it is over
//!   ([`Engine::synced`]) the others are over too: a request goes, a chat
//!   keeps its messages.
//! - Without a backup the first sync still brings the rooms of the chats.
//!   The peer record of each, once this phone has the account's record key,
//!   says who the peer is and which identity it had, and the chat goes on by
//!   that. When there is none that this phone can read, nothing goes out in
//!   the chat, and nothing comes in, until the user confirms the peer, or
//!   says which account it is.
//! - What the two wrote in the days before a chat came to this phone is still
//!   on the server. This phone shows as much of it as the key backup or a
//!   backup file has the keys of. Such a key does not say who wrote a
//!   message, so these bear a mark, and nothing else goes by them: the peer
//!   gets no receipt, they do not count as unread, and own ones do not go
//!   again. The same message takes the place of its marked copy once it comes
//!   from somebody who vouches for it, the peer's phone or a backup.
//! - What a backup has comes in while the engine rests ([`BackupImport`]),
//!   and what this phone has stays. Of two registrations of a peer the one
//!   counts that the user confirmed, then the one that was seen first. A
//!   message that the peer had not confirmed waits for the user when it comes
//!   from a file, as nobody knows whether it went since; the old phone, face
//!   to face, hands its messages over, and they go on from here. The next
//!   start of the engine compares what came in with the messages, because the
//!   app went on while it wrote the file.
//! - When the account's server goes back to a backup, it has lost the rooms of
//!   the chats that began after that. A chat with an account of another server
//!   goes on: this phone has its account join the room once more by way of that
//!   server, as soon as the user writes or within about an hour, and what goes
//!   through the room waits until then. The chat is over when that server does
//!   not let the account in, or gives no answer for a day. One with an account
//!   of the same server is over at once, and so is a request that the peer has
//!   not answered: the user has to ask again.
//! - The clock of the phone may be wrong, and the user may set it at any time.
//!   Once it is a minute ahead of the server's, messages bear the time of the
//!   server, and the chats in the list go by that too. What the server still
//!   has goes by its clock alone. What waits for later comes when it would
//!   have come, whatever the user does to the clock meanwhile.
//! - Messages go over a channel between the two phones when there is one,
//!   direct or through relays, and through relays only when one side hides
//!   its address; without a relay of its own server a phone has none then.
//!   While the app is open, this phone tries to have one to the
//!   peer of each chat that is on the screen or in which messages wait. A
//!   message waits for it, for two seconds until the peer answers and three
//!   in all, before it goes through the server; once the peer did not answer
//!   the next ones do not wait. When only the peer can help, its phone is
//!   asked to say when its app opens.
//! - A nudge asks the peer to open the app ([`Engine::nudge`]). It says
//!   nothing, so it goes through the server whatever the settings say. It is
//!   no message: it has no number, gets no receipt and is not tried again.
//!   When one comes in, nothing changes here. The server wakes the phone for
//!   it by a push rule of the account, which the engine keeps there for as
//!   long as the user wants to be asked ([`ACCEPT_NUDGES`]).
//! - What the user takes back is gone from this phone at once. If it may have
//!   left, the peer's phone is told, whatever the settings say, and the
//!   server is asked to delete every copy that this phone knows of, one that
//!   it hears of later too. The peer's phone goes by what this phone says,
//!   never by the server. An account that the user blocked is told as well,
//!   but only once. A chat that the user deletes is left when both are done.
//! - Once this account has another key, this phone tells the peers of its
//!   chats and those whom the user asked for one, so that they look at the
//!   account at once. Nobody else hears of it: no account that the user
//!   blocked, and none that asked and waits for an answer. A peer with a new
//!   identity of its own hears of it once the user confirmed that. When such
//!   a notice comes in, nothing changes here: what counts is what the
//!   identity provider says then.
//! - While the operator of the account's server has suspended the account
//!   ([`Deps::suspended`]), nothing that the user says goes to a peer: no
//!   message, no request and no answer to one, no nudge. The server refuses
//!   those that reach it, so there are no channels either, which would go
//!   past it. What waits stays, and goes from the engine that starts after
//!   the suspension. What the peers write comes in meanwhile, and they get
//!   receipts, settings and the word on what the user takes back.
//! - The files of a message go over the channel as well, on one of their own,
//!   so that no message waits for them. The message comes first and shows at
//!   once; the phone that lacks its files asks for them, and goes on from
//!   where it was when the channel broke off. Until all of them are here, and
//!   just what the message says, the peer gets no receipt, unless its phone
//!   says that it does not have them any more. Small ones come by
//!   themselves, the others once the user asks ([`Engine::download`]), and the
//!   peer hears of those that wait for that. Through relays go only those that
//!   the relays of both sides take. A larger one goes through the server if it
//!   may, and otherwise waits for a channel without relays.
//! - Through the server the files go before their message ([`Uploads`]), and
//!   what the user writes after it does not wait for them. The server has
//!   them encrypted for as long as the message, which alone says where they
//!   are and what opens them, so the receipt is for the message: the peer's
//!   phone can get them later, or from this one over a channel. The server
//!   lets go of them when nobody is to get them from there: a channel took
//!   the message before it was posted, or the user took it back. A file that
//!   the server does not take waits for a channel, and keeps no other
//!   message waiting.
//! - A file that this phone wants comes over a channel when there is one that
//!   takes it, and otherwise from the server, if the message says where it is
//!   there ([`Downloads`]). When the one does not have it any more, the other
//!   may: the server keeps it for some days, the peer's phone until the peer
//!   clears it. What came only through the server waits for the user, but for
//!   the small versions of images; what was on its way from the peer's phone
//!   goes on from the server by itself.

mod besides;
mod calls;
mod channels;
mod clock;
mod fetching;
mod files;
mod found;
mod gaps;
mod giving;
mod ignoring;
mod import;
mod incoming;
mod jobs;
mod link;
mod lost;
mod messages;
mod moving;
mod nudges;
mod pace;
mod past;
mod peers;
mod progress;
mod recalls;
mod rooms;
mod rotation;
mod route;
mod slow;
mod state;
mod stopper;
mod taking;
mod tasks;
mod uploads;

use std::collections::BTreeMap;
use std::future::{pending, ready};
use std::pin::pin;
use std::sync::Arc;

use futures::channel::{mpsc, oneshot};
use futures::future::{BoxFuture, join_all};
use futures::stream::{BoxStream, Fuse, StreamExt};
use futures::{FutureExt, select_biased};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
#[cfg(doc)]
use usir_types::archive::MessageRecord;
use usir_types::archive::{ArchiveChange, Mutation};
use usir_types::identity::{self, IdentityEvent};
use usir_types::lifecycle::LifecycleState;
use usir_types::matrix::SyncItem;
use usir_types::signaling::IncomingSignal;
use usir_types::transport::Connector;
use usir_types::{
    AppLifecycle, Archive, Clock, CommunityRef, Connectivity, ConversationId, Downloads, IdentityProvider, MasterKey,
    MatrixGateway, MessageId, NetworkState, PushRules, Result, Rng, RoomId, RoomKeyId, ServerTime, Signaling,
    Timestamp, Uploads, UserId, UsirError,
};

#[cfg(doc)]
use crate::codes;
use crate::delivery::DeliveryConfig;
#[cfg(doc)]
use crate::delivery::{Delivery, MAX_CONTENT_LEN};
use besides::Besides;
use channels::Happened;
use files::Files;
use jobs::Done;
use moving::Moving;
use state::Core;
use taking::News;

pub use crate::chat::{ChatAlert, ChatRequest, ChatState, OtherAccount};
pub use files::FileState;
pub use import::BackupImport;
pub use link::LinkConfig;
pub use moving::Transfer;
pub use progress::{MessageProgress, Progress, WaitsFor};
pub use route::FileRoute;
pub(crate) use state::Entry;

/// The setting "never through the server" of the direct chats that have no
/// choice of their own, a boolean. It is `false` until the user sets it, and
/// is part of the backups like every setting.
pub const NEVER_SERVER: &str = "privacy.never_use_server";
/// The same for "hide IP".
pub const HIDE_IP: &str = "privacy.hide_ip";
/// The setting whether members of the same communities may send this account
/// requests, a boolean; `true` until the user sets it. When it is off, this
/// phone declines them by itself. Requests that name no community, as those
/// by link or QR code, show either way.
pub const COMMUNITY_REQUESTS: &str = "privacy.requests_from_communities";
/// The setting whether the peers may ask this account to come online, a
/// boolean; `true` until the user sets it. The server does the asking, by a
/// push rule of the account that the engine writes or removes as soon as
/// there is a network.
pub const ACCEPT_NUDGES: &str = "privacy.accept_nudges";

/// What the engine works with.
#[derive(Clone)]
pub struct Deps {
    /// The homeserver.
    pub matrix: Arc<dyn MatrixGateway>,
    /// What it wakes this phone for.
    pub push_rules: Arc<dyn PushRules>,
    /// Identities of contacts and sealed records.
    pub identity: Arc<dyn IdentityProvider>,
    /// The local archive.
    pub archive: Arc<dyn Archive>,
    /// Takes the files of messages from there to the homeserver.
    pub uploads: Arc<dyn Uploads>,
    /// Brings them from the homeserver.
    pub downloads: Arc<dyn Downloads>,
    /// Time.
    pub clock: Arc<dyn Clock>,
    /// The time on the account's server. The messages go by it too: the user
    /// can have set the clock of the phone wrong.
    pub server_time: ServerTime,
    /// Random numbers.
    pub rng: Arc<dyn Rng>,
    /// The state of the network.
    pub connectivity: Arc<dyn Connectivity>,
    /// Whether the app is open.
    pub lifecycle: Arc<dyn AppLifecycle>,
    /// The way to the phones of the peers while there is no channel.
    pub signaling: Arc<dyn Signaling>,
    /// Sets up the channels, over the same signaling.
    pub connector: Arc<dyn Connector>,
    /// How large a file can be that goes through the relay of the account's
    /// server, in bytes, as its `server_info` says: 0 when that takes only
    /// messages, and `None` when there is no relay. Then "hide IP" cannot be
    /// turned on.
    pub relay_file_limit: Arc<dyn Fn() -> Option<u64> + Send + Sync>,
    /// How large a file can be that the account's server keeps, in bytes, as
    /// its `server_info` says; `None` when it does not say that, or nobody
    /// has asked it yet.
    pub server_file_limit: Arc<dyn Fn() -> Option<u64> + Send + Sync>,
    /// The values of the delivery protocol; how long the homeserver keeps
    /// messages is in its `server_info`.
    pub delivery: DeliveryConfig,
    /// How long messages wait for a channel, and how often this phone tries
    /// to set one up.
    pub link: LinkConfig,
    /// The operator of the account's server has suspended the account. An
    /// engine goes by this for as long as it runs: when a suspension begins
    /// or ends, another one takes its place.
    pub suspended: bool,
    /// Hears that the server refused what the engine sent by itself because
    /// the account is suspended, while [`Self::suspended`] says otherwise.
    /// Such a refusal of a call is in its answer.
    pub on_suspended: Arc<dyn Fn() + Send + Sync>,
}

/// What [`Engine::start_chat`] sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartChat {
    /// The peer.
    pub peer: UserId,
    /// The name the app knows the peer by, for example in the community
    /// whose member list it was found in.
    pub name: Option<String>,
    /// The community in whose member list the user found the peer.
    pub source: Option<CommunityRef>,
    /// The note, plain text of at most
    /// [`MAX_NOTE_CHARS`](crate::events::MAX_NOTE_CHARS) characters.
    pub note: Option<String>,
    /// The user confirmed that the note goes through the server although
    /// "never through the server" is on.
    pub note_via_server_confirmed: bool,
}

/// An account the user blocked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// An opaque name of the entry.
    pub id: String,
    /// The account.
    pub user: UserId,
    /// The name this phone knew it by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the app may show the account: not when it knows it only from
    /// a community's member list.
    pub shown: bool,
    /// Since when.
    pub since: Timestamp,
}

/// What the direct chats go by for an account ([`Engine::registered`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registered {
    /// Nothing: the user has had no chat with the account and has not
    /// confirmed its identity.
    Nothing,
    /// The master key that came with a request which waits for the user's
    /// answer. This phone saw it first with that request; the user has not
    /// said that it is the account's.
    Asked(MasterKey),
    /// The master key of a chat that the user started or accepted, even if
    /// the chat is gone by now, or the one that the user confirmed or met in
    /// person.
    Key(MasterKey),
    /// The user had a chat with the account, but which master key it went by
    /// is lost. Comes with restoring the chats from the server alone.
    Lost,
}

impl Registered {
    /// The same for a check of the account's identity.
    fn as_registration(&self) -> identity::Registration<'_> {
        match self {
            Self::Nothing => identity::Registration::None,
            Self::Asked(master_key) | Self::Key(master_key) => identity::Registration::Key(master_key),
            Self::Lost => identity::Registration::Lost,
        }
    }
}

type Reply<T> = oneshot::Sender<Result<T>>;

enum Command {
    Start(StartChat, Reply<ConversationId>),
    /// Accept, and whether to hide the address from the peer first.
    Accept(ConversationId, bool, Reply<()>),
    Decline(ConversationId, Reply<()>),
    Delete(ConversationId, Reply<()>),
    Open(ConversationId, Reply<()>),
    Close(ConversationId),
    Send {
        chat: ConversationId,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
        files: Files,
        reply: Reply<MessageId>,
    },
    AnswerServerQuestion {
        chat: ConversationId,
        message: MessageId,
        allow: bool,
        reply: Reply<()>,
    },
    SendNow(ConversationId, MessageId, Reply<()>),
    Recall(ConversationId, MessageId, Reply<()>),
    MarkRead(ConversationId, MessageId, Reply<()>),
    Nudge(ConversationId, Reply<()>),
    SetNeverServer(ConversationId, Option<bool>, Reply<()>),
    SetHideIp(ConversationId, Option<bool>, Reply<()>),
    Block {
        user: UserId,
        name: Option<String>,
        shown: bool,
        reply: Reply<()>,
    },
    Unblock(UserId, Reply<()>),
    Registered(UserId, Reply<Registered>),
    ChoosePeer(ConversationId, UserId, Reply<()>),
    Follow(ConversationId, mpsc::UnboundedSender<Vec<MessageProgress>>),
    FollowFiles(ConversationId, mpsc::UnboundedSender<BTreeMap<MessageId, FileState>>),
    Download(ConversationId, MessageId, Reply<()>),
    CancelDownload(ConversationId, MessageId, Reply<()>),
    /// A list shows the image of a message.
    Look(ConversationId, MessageId, Reply<()>),
    FileRoute(ConversationId, Reply<FileRoute>),
}

/// A chat that is on the screen ([`Engine::open`]), until this is dropped.
#[must_use = "the chat is open for as long as this is there"]
pub struct OpenChat {
    chat: ConversationId,
    commands: mpsc::UnboundedSender<Command>,
}

impl Drop for OpenChat {
    fn drop(&mut self) {
        // Without a runner there is nothing to do.
        let _ = self.commands.unbounded_send(Command::Close(self.chat.clone()));
    }
}

/// The handle to the engine. Clones reach the same engine; once all are
/// gone, and every [`OpenChat`], the [`Runner`] ends.
#[derive(Clone)]
pub struct Engine {
    commands: mpsc::UnboundedSender<Command>,
    syncs: mpsc::UnboundedSender<oneshot::Sender<()>>,
    moving: Moving,
}

impl Engine {
    /// The engine of the logged-in account, and the runner that does its
    /// work. Create it before the first sync: it listens from now on. Fails
    /// with `USIR_CLIENT_NO_SESSION` without a session.
    pub fn new(deps: Deps) -> Result<(Self, Runner)> {
        let session = deps.matrix.session().ok_or_else(UsirError::no_session)?;
        let (commands, received) = mpsc::unbounded();
        let (syncs, synced) = mpsc::unbounded();
        let (news, files) = mpsc::unbounded();
        let moving = Moving::default();
        let runner = Runner {
            commands: received,
            settings: settings_changes(deps.archive.as_ref()).fuse(),
            updates: message_updates(deps.archive.as_ref()).fuse(),
            items: deps.matrix.subscribe().fuse(),
            keys: deps.matrix.room_keys().fuse(),
            syncs: synced,
            identity: deps.identity.subscribe().fuse(),
            signals: deps.signaling.subscribe().fuse(),
            network: deps.connectivity.subscribe().fuse(),
            lifecycle: deps.lifecycle.subscribe().fuse(),
            besides: Besides::default(),
            files,
            core: Core::new(deps, session, news, moving.clone()),
        };
        let engine = Self {
            commands,
            syncs,
            moving,
        };
        Ok((engine, runner))
    }

    /// A sync of this device is over. The app says so after each one
    /// ([`MatrixGateway::sync_once`]), also when it brought nothing: only
    /// then does the engine know that a room which the device does not have
    /// is one that the account is out of, and that the list of a peer's
    /// devices is a new one.
    ///
    /// The future gives `true` once the archive has what this sync and those
    /// before it brought. The server gives most of it only once, so whoever
    /// keeps it as well, in case the app ends in between, can let go of it
    /// then. That can take long: while the disk is full, or as long as nobody
    /// runs the [`Runner`]. When the runner ends first, or has ended, it gives
    /// `false`, and what was kept is still needed. Dropping it changes nothing
    /// for the engine.
    pub fn synced(&self) -> impl Future<Output = bool> + Send + 'static {
        let (saved, answer) = oneshot::channel();
        // Without a runner nobody answers.
        let _ = self.syncs.unbounded_send(saved);
        answer.map(|saved| saved.is_ok())
    }

    async fn call<T>(&self, command: impl FnOnce(Reply<T>) -> Command) -> Result<T> {
        let (reply, answer) = oneshot::channel();
        let closed = || UsirError::closed("the engine of direct chats has ended");
        self.commands.unbounded_send(command(reply)).map_err(|_| closed())?;
        answer.await.map_err(|_| closed())?
    }

    /// Starts a direct chat: creates its room and sends the request. Gives
    /// the chat; the one with this peer that already waits or is active, if
    /// there is one, and then nothing is sent.
    ///
    /// Fails, with nothing sent, with `USIR_CLIENT_INVALID_INPUT` for this
    /// account itself, something that is no account, or a note that is too
    /// long, and with [`codes::PEER_BLOCKED`], [`codes::NOTE_UNCONFIRMED`],
    /// [`codes::PEER_UNAVAILABLE`], [`codes::IDENTITY_UNCONFIRMED`],
    /// [`codes::IDENTITY_UPDATING`] or [`codes::IDENTITY_REFUSED`], and with
    /// `M_USER_SUSPENDED` while the account is suspended. The server's
    /// refusals, such as `USIR_DM_REQUEST_LIMIT_EXCEEDED`, are passed on; the
    /// user decides whether to try again. When the archive cannot keep the
    /// new chat, its failure is passed on too: the peer gets no request then,
    /// and the room is given up.
    pub async fn start_chat(&self, start: StartChat) -> Result<ConversationId> {
        self.call(|reply| Command::Start(start, reply)).await
    }

    /// Accepts an incoming request; does nothing for an active chat. With
    /// `hide_ip` it first hides this phone's address from the peer, as
    /// [`Engine::set_hide_ip`] does; that stays when the rest fails.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` for a chat that is not there, also
    /// when the peer withdrew it meanwhile, with [`codes::WRONG_STATE`] for
    /// one that is no incoming request, and, with nothing answered, with
    /// [`codes::NO_RELAY`] for `hide_ip` without a relay, and otherwise as
    /// [`Engine::start_chat`] does.
    pub async fn accept(&self, chat: &ConversationId, hide_ip: bool) -> Result<()> {
        self.call(|reply| Command::Accept(chat.clone(), hide_ip, reply)).await
    }

    /// Declines an incoming request, which then is gone. The peer learns it
    /// as soon as there is a network.
    pub async fn decline(&self, chat: &ConversationId) -> Result<()> {
        self.call(|reply| Command::Decline(chat.clone(), reply)).await
    }

    /// Leaves a chat in any state and deletes it with its messages. A
    /// request that waits is withdrawn, an incoming one declined.
    pub async fn delete(&self, chat: &ConversationId) -> Result<()> {
        self.call(|reply| Command::Delete(chat.clone(), reply)).await
    }

    /// The user opens a chat. For as long as it is on the screen this phone
    /// tries to have a channel to the peer's, so that messages need not wait
    /// for one.
    ///
    /// Also brings [`ChatView::alerts`] up to date: checks the peer's
    /// identity again when the last check is more than a day old, but does
    /// not wait for what that finds. Asks no server about an account that is
    /// blocked or whose request the user has not answered, which could show
    /// it that this phone is online. Fails with `USIR_CLIENT_NOT_FOUND`.
    pub async fn open(&self, chat: &ConversationId) -> Result<OpenChat> {
        let open = OpenChat {
            chat: chat.clone(),
            commands: self.commands.clone(),
        };
        self.call(|reply| Command::Open(chat.clone(), reply)).await?;
        Ok(open)
    }

    /// Sends a message in an active chat: `content` is a Matrix message
    /// content of at most [`MAX_CONTENT_LEN`], `reply_to` the message it
    /// answers. Gives its ID once the archive has it, and from then on it
    /// goes as soon as there is a way; [`Delivery::outgoing_key`] names the
    /// record that says how far it is.
    ///
    /// Fails, with nothing sent or kept, with `USIR_CLIENT_NOT_FOUND`, with
    /// [`codes::WRONG_STATE`] for a chat that is not active, with
    /// [`codes::PEER_BLOCKED`], with `M_USER_SUSPENDED` while the account is
    /// suspended, and with `USIR_CLIENT_INVALID_INPUT` for content that is no
    /// message, that is too long, of which the server could read something, or
    /// that says it has files ([`Engine::send_files`]).
    pub async fn send(
        &self,
        chat: &ConversationId,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
    ) -> Result<MessageId> {
        self.send_files(chat, content, reply_to, |_, _| Vec::new()).await
    }

    /// Sends a message with files that the archive has, which nothing owns
    /// yet: an image, a voice message or any other file. `content` says how
    /// large each is and what its hash is, as
    /// [`files_of`](usir_types::content::files_of) reads it. `files` gives
    /// what makes them the message's ([`Mutation::PutFile`]), once it has its
    /// ID; that is one commit with the message.
    ///
    /// The peer's phone gets them from the archive when there is a channel;
    /// otherwise they go to the server first, if the message may go there.
    /// They have to stay until the peer has them, so they bear a note
    /// meanwhile, and the user's clearing leaves them.
    ///
    /// Fails as [`Engine::send`] does, with `USIR_CLIENT_INVALID_INPUT` when
    /// `files` and what the message says do not go together, and with
    /// [`codes::FILE_TOO_LARGE`] when the two phones reach each other only
    /// through relays now, and neither those nor the server, if the message
    /// may go there, take a file that large. Whatever it fails with, the files
    /// are the caller's to delete.
    pub async fn send_files(
        &self,
        chat: &ConversationId,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
        files: impl FnOnce(&ConversationId, &MessageId) -> Vec<Mutation> + Send + 'static,
    ) -> Result<MessageId> {
        self.call(|reply| Command::Send {
            chat: chat.clone(),
            content,
            reply_to,
            files: Box::new(files),
            reply,
        })
        .await
    }

    /// The files of messages in a chat that come to this phone, or that did
    /// not come: now, and again after every change. This is about the image,
    /// the voice message or the other file itself; for the small version of an
    /// image see [`Engine::small`]. One that is not on this phone and that this
    /// does not name comes once the user asks for it ([`Engine::download`]).
    /// Ends when the chat is gone.
    pub fn files(&self, chat: &ConversationId) -> BoxStream<'static, BTreeMap<MessageId, FileState>> {
        let (sender, receiver) = mpsc::unbounded();
        // Without a runner the stream ends at once.
        let _ = self.commands.unbounded_send(Command::FollowFiles(chat.clone(), sender));
        receiver.boxed()
    }

    /// The user asks for the file of a message. It comes from the peer's
    /// phone when there is a channel, and otherwise from the server, if that
    /// has it. When the one does not have it any more, the other may. From the
    /// peer's phone it goes on from where it was when it broke off.
    /// [`Engine::files`] says how it goes. Does nothing for one that is here.
    ///
    /// The peer's phone gives only the files of the peer's own messages, and
    /// only while the two are in the chat.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` for anything but a message with a
    /// file.
    pub async fn download(&self, chat: &ConversationId, message: &MessageId) -> Result<()> {
        self.call(|reply| Command::Download(chat.clone(), message.clone(), reply))
            .await
    }

    /// The user does not want the file of a message now. What came of it from
    /// the peer's phone stays, for when the user asks for it again. Does
    /// nothing for one that is not to come.
    pub async fn cancel_download(&self, chat: &ConversationId, message: &MessageId) -> Result<()> {
        self.call(|reply| Command::CancelDownload(chat.clone(), message.clone(), reply))
            .await
    }

    /// Has the peer's phone give what a list shows for a message with an
    /// image: the small version, or the image itself when that is no larger.
    /// Those of a message that came straight from there are on their way
    /// already. When the server has it, whoever shows the list gets it from
    /// there.
    ///
    /// Waits until the archive has it, however long the peer's phone cannot be
    /// reached, or until it does not come any more: the archive says which.
    /// Dropping this changes nothing about that.
    ///
    /// Fails with `USIR_CLIENT_UNSUPPORTED` for anything but a message with an
    /// image that a list can show, and with `USIR_CLIENT_NOT_FOUND` when
    /// nobody has that any more.
    pub async fn small(&self, chat: &ConversationId, message: &MessageId) -> Result<()> {
        self.call(|reply| Command::Look(chat.clone(), message.clone(), reply))
            .await
    }

    /// How much of the file of a message has gone over the channel to the
    /// peer's phone, or come from there: now, and whenever that changes.
    /// `None` while it is not on its way there. That is many times a second,
    /// so whoever shows it only looks as often as that is of use, and leaves
    /// out what came in between.
    pub fn transfer(&self, chat: &ConversationId, message: &MessageId) -> BoxStream<'static, Option<Transfer>> {
        self.moving.follow((chat.clone(), message.clone()))
    }

    /// Which way a file would go to the peer if the user sent it now, and how
    /// large it can be there. This looks for the peer's phone, which can take
    /// some seconds.
    ///
    /// [`Engine::send_files`] itself only refuses what goes nowhere. A file
    /// larger than what is said here for the server waits for the peer's phone
    /// instead.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND`.
    pub async fn file_route(&self, chat: &ConversationId) -> Result<FileRoute> {
        self.call(|reply| Command::FileRoute(chat.clone(), reply)).await
    }

    /// The messages of this side that the peer's phone has not confirmed, in
    /// the order in which they were written, and how far each is: now, and
    /// again after every change. One that is not among them any more is
    /// confirmed; [`Delivery::outgoing_key`] names the record that says which
    /// ways it went. Ends when the chat is gone.
    pub fn progress(&self, chat: &ConversationId) -> BoxStream<'static, Vec<MessageProgress>> {
        let (sender, receiver) = mpsc::unbounded();
        // Without a runner the stream ends at once.
        let _ = self.commands.unbounded_send(Command::Follow(chat.clone(), sender));
        receiver.boxed()
    }

    /// The user's answer to [`Progress::AsksForServer`], for this one
    /// message: with `allow` it goes through the server, otherwise it waits,
    /// and the user can still allow it later. It holds until the peer's phone
    /// has the message, also when the server deletes it before that. Does
    /// nothing for a message that the peer's phone has, and a message that is
    /// on its way to the server right now still goes there.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` for anything but a message of this
    /// side, and to allow it with [`codes::WRONG_STATE`] when the peer keeps
    /// its messages off the server, which the user cannot change, and as
    /// [`Engine::send`] does when no message can be sent.
    pub async fn answer_server_question(&self, chat: &ConversationId, message: &MessageId, allow: bool) -> Result<()> {
        self.call(|reply| Command::AnswerServerQuestion {
            chat: chat.clone(),
            message: message.clone(),
            allow,
            reply,
        })
        .await
    }

    /// Lets a message go that came with a backup file
    /// ([`WaitsFor::FromBackup`]), or tries one again that the server refused
    /// ([`Progress::Failed`]), and those behind it. Does nothing for a message
    /// that went meanwhile.
    /// Fails with `USIR_CLIENT_NOT_FOUND` for anything but a message of this
    /// side, and as [`Engine::send`] does when no message can be sent.
    pub async fn send_now(&self, chat: &ConversationId, message: &MessageId) -> Result<()> {
        self.call(|reply| Command::SendNow(chat.clone(), message.clone(), reply))
            .await
    }

    /// Takes a message of this side back. One that never left this phone goes
    /// away without a trace. Of any other the archive keeps only that it was
    /// taken back ([`MessageRecord::recalled_by`]). The peer's phone hears of
    /// it and keeps no more either, and the server deletes its copies, both
    /// as soon as there is a way. No setting holds that up: what goes through
    /// the server says nothing but which message is meant. Answers once the
    /// archive has it, and does nothing for a message that was taken back.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` for anything but a message of this
    /// side.
    pub async fn recall(&self, chat: &ConversationId, message: &MessageId) -> Result<()> {
        self.call(|reply| Command::Recall(chat.clone(), message.clone(), reply))
            .await
    }

    /// Asks the peer of an active chat to open its app: its phone shows who
    /// asks, unless the peer turned that off, of which nobody hears. Whether
    /// the peer is online, the call does not say either; it ends when the
    /// server has the nudge. That goes through the server also when "never
    /// through the server" is on, as it says nothing.
    ///
    /// The user can do so three times an hour for each peer. Beyond that it
    /// fails with `RateLimited` (`USIR_DM_NUDGE_LIMIT_EXCEEDED`) and the time
    /// after which it goes again. The server may allow fewer, and then
    /// refuses in the same way.
    ///
    /// Fails as [`Engine::send`] does when no message can be sent, and with
    /// [`codes::IDENTITY_UNCONFIRMED`], [`codes::IDENTITY_UPDATING`] or
    /// [`codes::IDENTITY_REFUSED`]. Without a network it fails with
    /// `Network`, and with `Unavailable` while the account's server has lost
    /// the room of the chat. It is not tried again.
    pub async fn nudge(&self, chat: &ConversationId) -> Result<()> {
        self.call(|reply| Command::Nudge(chat.clone(), reply)).await
    }

    /// The user has seen the messages of a chat up to `last` and including
    /// it. Unread are only those behind it then. Fails with
    /// `USIR_CLIENT_NOT_FOUND` when there is no such message.
    pub async fn mark_read(&self, chat: &ConversationId, last: &MessageId) -> Result<()> {
        self.call(|reply| Command::MarkRead(chat.clone(), last.clone(), reply))
            .await
    }

    /// Sets the chat's own "never through the server", or with `None` has it
    /// follow the default. It holds for this phone at once, except for a
    /// message that is on its way to the server right now; the peer's phone
    /// learns it in an encrypted message.
    pub async fn set_never_server(&self, chat: &ConversationId, choice: Option<bool>) -> Result<()> {
        self.call(|reply| Command::SetNeverServer(chat.clone(), choice, reply))
            .await
    }

    /// Sets whether to hide this phone's address from the peer, or with
    /// `None` has it follow the default. It is about the peer, so it holds
    /// for every chat with it: there are two when both sides asked at the
    /// same time. A channel that shows the address closes at once, and the
    /// next one goes through relays. Once neither side hides its address any
    /// more, one that goes through relays for that gives way to the next, too.
    /// Turning it on fails with [`codes::NO_RELAY`] when the account's server
    /// has no relay.
    pub async fn set_hide_ip(&self, chat: &ConversationId, choice: Option<bool>) -> Result<()> {
        self.call(|reply| Command::SetHideIp(chat.clone(), choice, reply)).await
    }

    /// The user says which of [`ChatView::others`] the peer of a chat is, as
    /// [`ChatAlert::PeerChoiceNeeded`] asks. The chat goes on with that
    /// account: by what this phone knows of it from another chat, or else by
    /// the identity that its server shows. When that fails its check, or is
    /// not the one that this phone knows, the chat has the alert for that.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` for an account that is not one of
    /// them, with [`codes::WRONG_STATE`] when there is nothing to choose, and
    /// with [`codes::PEER_UNAVAILABLE`] when nobody can say which identity the
    /// account has.
    pub async fn choose_peer(&self, chat: &ConversationId, peer: &UserId) -> Result<()> {
        self.call(|reply| Command::ChoosePeer(chat.clone(), peer.clone(), reply))
            .await
    }

    /// Blocks an account; does nothing when it is blocked. `name` and
    /// `shown` are for [`Block`]. Fails with `USIR_CLIENT_INVALID_INPUT` for
    /// this account itself, and for what is not an account ID. The server of
    /// this account hears of it as soon as it can be reached.
    pub async fn block(&self, user: UserId, name: Option<String>, shown: bool) -> Result<()> {
        self.call(|reply| Command::Block {
            user,
            name,
            shown,
            reply,
        })
        .await
    }

    /// Unblocks an account; does nothing when it is not blocked.
    pub async fn unblock(&self, user: UserId) -> Result<()> {
        self.call(|reply| Command::Unblock(user, reply)).await
    }

    /// The master key that the direct chats go by for `user`, for other
    /// modules that are about to trust the account with something. Asks no
    /// server. Whatever the identity provider reported before the call
    /// counts, such as that the user just confirmed the account.
    pub async fn registered(&self, user: UserId) -> Result<Registered> {
        self.call(|reply| Command::Registered(user, reply)).await
    }
}

/// Something for every change of the settings that the engine goes by.
fn settings_changes(archive: &dyn Archive) -> BoxStream<'static, ()> {
    let is_ours = |change: &ArchiveChange| match change {
        ArchiveChange::SettingChanged { key } => {
            [NEVER_SERVER, HIDE_IP, COMMUNITY_REQUESTS, ACCEPT_NUDGES].contains(&key.as_str())
        }
        _ => false,
    };
    let changes = archive.changes();
    changes
        .filter_map(move |changes| ready(changes.iter().any(is_ours).then_some(())))
        .boxed()
}

/// The messages that change in the archive, or whose files do.
fn message_updates(archive: &dyn Archive) -> BoxStream<'static, Vec<(ConversationId, MessageId)>> {
    let updated = |change| match change {
        ArchiveChange::MessageUpdated { conversation, id } => Some((conversation, id)),
        _ => None,
    };
    let changes = archive.changes();
    let messages = changes.map(move |changes| changes.into_iter().filter_map(updated).collect());
    messages.filter(|messages: &Vec<_>| ready(!messages.is_empty())).boxed()
}

/// A step at work.
type Job = BoxFuture<'static, Done>;

/// Does the engine's work; see the module documentation.
pub struct Runner {
    core: Core,
    commands: mpsc::UnboundedReceiver<Command>,
    settings: Fuse<BoxStream<'static, ()>>,
    updates: Fuse<BoxStream<'static, Vec<(ConversationId, MessageId)>>>,
    items: Fuse<BoxStream<'static, SyncItem>>,
    keys: Fuse<BoxStream<'static, Vec<(RoomId, RoomKeyId)>>>,
    syncs: mpsc::UnboundedReceiver<oneshot::Sender<()>>,
    identity: Fuse<BoxStream<'static, IdentityEvent>>,
    signals: Fuse<BoxStream<'static, IncomingSignal>>,
    network: Fuse<BoxStream<'static, NetworkState>>,
    lifecycle: Fuse<BoxStream<'static, LifecycleState>>,
    besides: Besides,
    files: mpsc::UnboundedReceiver<News>,
}

enum Input {
    /// The user changed a setting.
    Settings,
    Command(Command),
    Done(Done),
    Identity(IdentityEvent),
    Item(SyncItem),
    /// Room keys came, from wherever.
    Keys(Vec<(RoomId, RoomKeyId)>),
    Signal(Box<IncomingSignal>),
    /// Something happened to a file on a channel.
    File(News),
    /// These messages changed in the archive, or their files.
    Updated(Vec<(ConversationId, MessageId)>),
    /// Something happened to a channel, or a step that nobody waits for is
    /// over.
    Channel(Option<Happened>),
    /// A sync is over, and who waits until the archive has everything of it.
    Synced(oneshot::Sender<()>),
    Network(NetworkState),
    Lifecycle(LifecycleState),
    /// A task is due, or saving is tried again.
    Due,
    /// Every [`Engine`] is gone.
    Closed,
}

impl Core {
    async fn on_input(&mut self, input: Input) {
        match input {
            Input::Settings => self.settings_due = true,
            Input::Command(command) => self.on_command(command).await,
            Input::Done(done) => self.on_done(done).await,
            Input::Identity(event) => self.on_identity(event).await,
            Input::Item(item) => self.on_item(item).await,
            Input::Keys(keys) => self.on_room_keys(keys),
            Input::Signal(signal) => self.on_signal(*signal).await,
            Input::File(news) => self.on_file(news),
            Input::Updated(messages) => self.on_updated(messages).await,
            Input::Channel(Some(happened)) => self.on_channel(happened).await,
            Input::Synced(saved) => self.on_synced(saved).await,
            Input::Network(state) => self.on_network(state),
            Input::Lifecycle(state) => self.on_foreground(state == LifecycleState::Foreground),
            Input::Channel(None) | Input::Due => {}
            Input::Closed => {
                self.hang_up_all();
                join_all(self.loose_ends.take()).await;
            }
        }
    }
}

impl Runner {
    /// Reads the chats from the archive and works until every [`Engine`] is
    /// gone. Fails when the archive cannot be read. The future may move
    /// between threads, so that it can be a task of the app's runtime.
    pub fn run(self) -> impl Future<Output = Result<()>> + Send {
        self.work()
    }

    async fn work(mut self) -> Result<()> {
        self.core.load().await?;
        loop {
            self.besides.go_on_during(self.core.settle()).await;
            let jobs = self.besides.go_on_during(self.core.start_jobs()).await;
            self.besides.jobs.extend(jobs);
            self.besides.channels.extend(self.core.channel_steps());
            let input = self.next_of_concern().await;
            self.core.mind_the_clock();
            let is_last = matches!(input, Input::Closed);
            self.besides.go_on_during(self.core.on_input(input)).await;
            if is_last {
                return Ok(());
            }
        }
    }

    /// The next input, without those that change nothing here.
    async fn next_of_concern(&mut self) -> Input {
        loop {
            match self.next().await {
                Input::Item(item) if !self.core.concerns(&item) => {}
                Input::Channel(None) => {}
                Input::Updated(messages) if !messages.iter().any(|key| self.core.has_want(key)) => {}
                input => return input,
            }
        }
    }

    async fn next(&mut self) -> Input {
        let clock = self.core.clock();
        let due = self.core.next_due();
        let mut due = pin!(
            async move {
                match due {
                    Some(due) => clock.sleep(due.saturating_duration_since(clock.now())).await,
                    None => pending().await,
                }
            }
            .fuse()
        );
        select_biased! {
            // First, so that a call finds what the user confirmed before it.
            event = self.identity.select_next_some() => Input::Identity(event),
            // Before the message that the user sends right after it.
            () = self.settings.select_next_some() => Input::Settings,
            command = self.commands.next() => command.map_or(Input::Closed, Input::Command),
            done = self.besides.jobs.select_next_some() => Input::Done(done),
            item = self.items.select_next_some() => Input::Item(item),
            keys = self.keys.select_next_some() => Input::Keys(keys),
            // An offer of the peer comes before the answer that it gave
            // later, which the connector takes in.
            signal = self.signals.select_next_some() => Input::Signal(Box::new(signal)),
            // Before the end of the channel that it came on.
            news = self.files.select_next_some() => Input::File(news),
            messages = self.updates.select_next_some() => Input::Updated(messages),
            happened = self.besides.channels.select_next_some() => Input::Channel(happened),
            // After the items that the sync brought.
            saved = self.syncs.select_next_some() => Input::Synced(saved),
            state = self.network.select_next_some() => Input::Network(state),
            state = self.lifecycle.select_next_some() => Input::Lifecycle(state),
            () = due => Input::Due,
        }
    }
}
