// SPDX-License-Identifier: AGPL-3.0-only

//! The engine of direct chats: requests and consent, and the registration of
//! the peer ("a direct chat has only two people").
//!
//! [`Engine`] is the handle that the app's calls go through; [`Runner`] owns
//! the state and does the work, one input at a time: calls, sync items (C2),
//! identity events, and the outcomes of the network steps it started. Steps
//! that need the network never hold up the others. Everything the user
//! decided is in the archive before the network hears of it, and what is
//! still owed to the network is tried until it goes through, after a restart
//! too.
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
//! - A room that another account created, that a community uses, or that
//!   somebody else is in never becomes a chat, whatever the server says, and
//!   is not left either. A chat that is registered stays one, whatever the
//!   server says about its room later.
//! - Only the user accepts, on this phone. A server that says this account
//!   joined a room changes nothing.
//! - Before the user answers, an account that asks does not learn when this
//!   phone is online. Whatever it or its server does, the phone looks nothing
//!   up and leaves no room; that of a request which a newer one replaced is
//!   left with the answer. Only the check of who sent a request may show,
//!   and one that fails is not repeated for long.
//! - The peer is registered with its master key when this phone sends or gets
//!   the request, and the key rule of the room follows the registration, so
//!   that room keys go to the registered peer alone. A peer record, sealed,
//!   keeps a copy on the server. When the peer's identity changes, the
//!   registration stays until the user confirms the new one. It outlives the
//!   chats: an account that comes back with another identity shows as such,
//!   and so does one that the user met or confirmed before the first chat.
//! - A peer that changes its identity key has a declaration that does not fit
//!   its new master key for some seconds. The chat says that the peer is
//!   updating and sends nothing; only what still does not fit a minute later
//!   is a warning.
//! - An account that the user blocked gets no answer and its requests do not
//!   show. A block is per account and outlives the chats.
//!
//! Still to come: messages through the server and the delivery settings,
//! connections, restoring the registration from peer records, the community
//! that a request names, and the block list on the server (C2 has no call for
//! it yet).

mod calls;
mod incoming;
mod jobs;
mod peers;
mod rooms;
mod state;
mod tasks;

use std::future::pending;
use std::pin::pin;
use std::sync::Arc;

use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use futures::stream::{BoxStream, Fuse, FuturesUnordered, StreamExt};
use futures::{FutureExt, select_biased};
use serde::{Deserialize, Serialize};
use usir_types::identity::IdentityEvent;
use usir_types::matrix::SyncItem;
use usir_types::{
    Archive, Clock, Connectivity, ConversationId, IdentityProvider, MasterKey, MatrixGateway, NetworkState, Result,
    Rng, Timestamp, UserId, UsirError,
};

#[cfg(doc)]
use crate::codes;
use crate::events::CommunityRef;
use jobs::Done;
use state::Core;

pub use crate::chat::{ChatAlert, ChatRequest, ChatState};

/// The setting "never through the server" of all direct chats, a boolean.
pub const NEVER_SERVER: &str = "dm.never_server";

/// What the engine works with.
#[derive(Clone)]
pub struct Deps {
    /// The homeserver.
    pub matrix: Arc<dyn MatrixGateway>,
    /// Identities of contacts and sealed records.
    pub identity: Arc<dyn IdentityProvider>,
    /// The local archive.
    pub archive: Arc<dyn Archive>,
    /// Time.
    pub clock: Arc<dyn Clock>,
    /// Random numbers.
    pub rng: Arc<dyn Rng>,
    /// The state of the network.
    pub connectivity: Arc<dyn Connectivity>,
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

/// A direct chat as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatView {
    /// The conversation in the archive.
    pub id: ConversationId,
    /// The peer.
    pub peer: UserId,
    /// The name the app gave when it sent the request.
    pub name: Option<String>,
    /// The peer's display name in the room.
    pub display_name: Option<String>,
    /// Where the chat stands.
    pub state: ChatState,
    /// The request, while it waits or after it was declined.
    pub request: Option<ChatRequest>,
    /// The user blocked the peer.
    pub blocked: bool,
    /// What the user should know, in the order of [`ChatAlert`].
    pub alerts: Vec<ChatAlert>,
    /// The time of the last activity.
    pub last_activity: Timestamp,
}

/// A change of the direct chats ([`Engine::chats`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatChange {
    /// Every chat; always first.
    Reset(Vec<ChatView>),
    /// The chat is new or changed.
    Put(ChatView),
    /// The chat is gone.
    Removed(ConversationId),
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

type Reply<T> = oneshot::Sender<Result<T>>;

enum Command {
    Start(StartChat, Reply<ConversationId>),
    Accept(ConversationId, Reply<()>),
    Decline(ConversationId, Reply<()>),
    Delete(ConversationId, Reply<()>),
    CheckPeer(ConversationId, Reply<()>),
    Block {
        user: UserId,
        name: Option<String>,
        shown: bool,
        reply: Reply<()>,
    },
    Unblock(UserId, Reply<()>),
    Registered(UserId, Reply<Registered>),
    WatchChats(mpsc::UnboundedSender<ChatChange>),
    WatchBlocks(mpsc::UnboundedSender<Vec<Block>>),
}

/// The handle to the engine. Clones reach the same engine; once all are
/// gone, the [`Runner`] ends.
#[derive(Clone)]
pub struct Engine {
    commands: mpsc::UnboundedSender<Command>,
}

impl Engine {
    /// The engine of the logged-in account, and the runner that does its
    /// work. Create it before the first sync: it listens from now on. Fails
    /// with `USIR_CLIENT_NO_SESSION` without a session.
    pub fn new(deps: Deps) -> Result<(Self, Runner)> {
        let session = deps.matrix.session().ok_or_else(UsirError::no_session)?;
        let (commands, received) = mpsc::unbounded();
        let runner = Runner {
            commands: received,
            items: deps.matrix.subscribe().fuse(),
            identity: deps.identity.subscribe().fuse(),
            network: deps.connectivity.subscribe().fuse(),
            jobs: FuturesUnordered::new(),
            core: Core::new(deps, session),
        };
        Ok((Self { commands }, runner))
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
    /// [`codes::IDENTITY_UPDATING`] or [`codes::IDENTITY_REFUSED`]. The
    /// server's refusals, such as `USIR_DM_REQUEST_LIMIT_EXCEEDED`, are
    /// passed on; the user decides whether to try again. When the archive
    /// cannot keep the new chat, its failure is passed on too: the peer gets
    /// no request then, and the room is given up.
    pub async fn start_chat(&self, start: StartChat) -> Result<ConversationId> {
        self.call(|reply| Command::Start(start, reply)).await
    }

    /// Accepts an incoming request; does nothing for an active chat. Fails
    /// with `USIR_CLIENT_NOT_FOUND` for a chat that is not there, also when
    /// the peer withdrew it meanwhile, with [`codes::WRONG_STATE`] for one
    /// that is no incoming request, and, with nothing answered, as
    /// [`Engine::start_chat`] does.
    pub async fn accept(&self, chat: &ConversationId) -> Result<()> {
        self.call(|reply| Command::Accept(chat.clone(), reply)).await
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

    /// Brings [`ChatView::alerts`] up to date; for when the user opens the
    /// chat. Checks the peer's identity again when the last check is more
    /// than a day old, but does not wait for what that finds. Asks no server
    /// about an account that is blocked or whose request the user has not
    /// answered, which could show it that this phone is online.
    pub async fn check_peer(&self, chat: &ConversationId) -> Result<()> {
        self.call(|reply| Command::CheckPeer(chat.clone(), reply)).await
    }

    /// Blocks an account; does nothing when it is blocked. `name` and
    /// `shown` are for [`Block`]. Fails with `USIR_CLIENT_INVALID_INPUT` for
    /// this account itself.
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

    /// The direct chats: all of them first, then every change. In no
    /// particular order.
    pub fn chats(&self) -> BoxStream<'static, ChatChange> {
        let (sender, receiver) = mpsc::unbounded();
        // Without a runner the stream ends at once.
        let _ = self.commands.unbounded_send(Command::WatchChats(sender));
        receiver.boxed()
    }

    /// The blocked accounts, and again after every change.
    pub fn blocks(&self) -> BoxStream<'static, Vec<Block>> {
        let (sender, receiver) = mpsc::unbounded();
        let _ = self.commands.unbounded_send(Command::WatchBlocks(sender));
        receiver.boxed()
    }
}

/// A step at work.
type Job = BoxFuture<'static, Done>;

/// Does the engine's work; see the module documentation.
pub struct Runner {
    core: Core,
    commands: mpsc::UnboundedReceiver<Command>,
    items: Fuse<BoxStream<'static, SyncItem>>,
    identity: Fuse<BoxStream<'static, IdentityEvent>>,
    network: Fuse<BoxStream<'static, NetworkState>>,
    jobs: FuturesUnordered<Job>,
}

enum Input {
    Command(Command),
    Done(Done),
    Identity(IdentityEvent),
    Item(SyncItem),
    Network(NetworkState),
    /// A task is due, or saving is tried again.
    Due,
    /// Every [`Engine`] is gone.
    Closed,
}

impl Runner {
    /// Reads the chats from the archive and works until every [`Engine`] is
    /// gone. Fails when the archive cannot be read.
    pub async fn run(mut self) -> Result<()> {
        self.core.load().await?;
        loop {
            self.core.settle().await;
            self.jobs.extend(self.core.start_jobs());
            match self.next().await {
                Input::Command(command) => self.core.on_command(command).await,
                Input::Done(done) => self.core.on_done(done).await,
                Input::Identity(event) => self.core.on_identity(event).await,
                Input::Item(item) => self.core.on_item(item).await,
                Input::Network(state) => self.core.on_network(state),
                Input::Due => {}
                Input::Closed => return Ok(()),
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
            command = self.commands.next() => command.map_or(Input::Closed, Input::Command),
            done = self.jobs.select_next_some() => Input::Done(done),
            item = self.items.select_next_some() => Input::Item(item),
            state = self.network.select_next_some() => Input::Network(state),
            () = due => Input::Due,
        }
    }
}
