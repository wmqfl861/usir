// SPDX-License-Identifier: AGPL-3.0-only

//! How far the messages of this side are, for the app: on their way, or what
//! they wait for. The [`Delivery`] of a chat knows where each message is, and
//! the engine what keeps those that are still on this phone.

use std::collections::{BTreeMap, BTreeSet};

use futures::channel::mpsc;
use usir_types::error_codes::USIR_MEDIA_TOO_LARGE;
use usir_types::{ConversationId, MessageId, UsirError};

#[cfg(doc)]
use super::Engine;
use super::calls::peer_blocked;
use super::files::FileState;
use super::messages::peer_never_server;
use super::route::too_large;
use super::state::Core;
use super::tasks::{Task, Trouble};
use crate::chat::{Chat, ChatState, Standing};
#[cfg(doc)]
use crate::delivery::Delivery;
use crate::delivery::{OutgoingState, Path, Unconfirmed};

/// A message of this side that the peer's phone has not confirmed
/// ([`Engine::progress`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageProgress {
    /// The message.
    pub id: MessageId,
    /// How far it is.
    pub progress: Progress,
    /// The ways it went so far. It may have been lost on them.
    pub paths: BTreeSet<Path>,
}

/// How far a message is that the peer's phone has not confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// It goes now or in a moment.
    Leaving,
    /// It waits on this phone, and goes by itself once what it waits for is
    /// there.
    Waits(WaitsFor),
    /// The peer's phone cannot be reached now, this side keeps its messages
    /// off the server and the peer does not. The user decides whether this
    /// one goes through the server ([`Engine::answer_server_question`]). It
    /// waits meanwhile, and goes without the server when the peer comes
    /// first.
    AsksForServer,
    /// It left this phone.
    Sent,
    /// The server deleted it before the peer's phone fetched it. It goes
    /// again by itself once the peer is back.
    NotReceived,
    /// It does not go as things are: the chat is not active, the user blocked
    /// the peer, the account is suspended, the relays do not take a file that
    /// large and it may not go through the server, or the server refuses the
    /// message or its file. When it is the server, [`Engine::send_now`] tries
    /// again. Or the phone is full ([`STORAGE_FULL`]), and it goes by itself
    /// once there is space.
    ///
    /// [`STORAGE_FULL`]: usir_types::archive::codes::STORAGE_FULL
    Failed(UsirError),
}

/// What a message waits for on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// The network, or the user's own server: an answer of it, or the room of
    /// the chat, which it has lost and gets back from the peer's.
    Network,
    /// The peer's phone: this side keeps its messages off the server, and
    /// the user made no exception for this one.
    MyChoice,
    /// The peer's phone: the peer keeps its messages off the server. The user
    /// cannot make an exception from that.
    PeerChoice,
    /// The peer's phone: both do.
    BothChoices,
    /// The peer's phone, which has not told whether the peer keeps messages
    /// off the server.
    PeerChoiceUnknown,
    /// The peer's phone: the file is larger than the server takes.
    LargeFile,
    /// The peer, who has the message, to ask for its file: one that large does
    /// not come by itself.
    PeerToAsk,
    /// The identity of the peer to be certain. The user has to deal with an
    /// alert of the chat first, or it takes a moment.
    PeerIdentity,
    /// The user, who says whether it goes ([`Engine::send_now`]) or takes it
    /// back: it came with a backup file, from which nobody can tell whether
    /// it is out of date or went out since.
    FromBackup,
}

/// Somebody who follows the messages of a chat, or its files.
pub(super) struct Follower<T> {
    chat: ConversationId,
    to: mpsc::UnboundedSender<T>,
    /// What it heard last.
    last: T,
}

impl<T: Clone + PartialEq> Follower<T> {
    /// Tells `to` how it is `now`; `None` when nobody listens.
    fn new(chat: ConversationId, to: mpsc::UnboundedSender<T>, now: T) -> Option<Self> {
        to.unbounded_send(now.clone()).ok()?;
        Some(Self { chat, to, last: now })
    }

    /// Tells what changed. `false` when nobody listens any more, or the chat
    /// is not there.
    fn tell(&mut self, core: &Core, now: impl FnOnce(&Core, &ConversationId) -> T) -> bool {
        if self.to.is_closed() || !core.chats.contains_key(&self.chat) {
            return false;
        }
        let now = now(core, &self.chat);
        if now != self.last {
            // Nobody listens any more when that fails.
            let _ = self.to.unbounded_send(now.clone());
            self.last = now;
        }
        true
    }
}

impl Core {
    /// Tells `to` how far the messages of a chat are, now and after every
    /// change.
    pub fn follow(&mut self, chat: ConversationId, to: mpsc::UnboundedSender<Vec<MessageProgress>>) {
        let now = self.progress(&chat);
        self.followers.extend(Follower::new(chat, to, now));
    }

    /// The same for the files that are to come.
    pub fn follow_files(&mut self, chat: ConversationId, to: mpsc::UnboundedSender<BTreeMap<MessageId, FileState>>) {
        let now = self.files(&chat);
        self.file_followers.extend(Follower::new(chat, to, now));
    }

    /// Tells what changed, and lets go of who follows a chat that is not
    /// there.
    pub fn show_progress(&mut self) {
        let mut followers = std::mem::take(&mut self.followers);
        followers.retain_mut(|follower| follower.tell(self, Self::progress));
        self.followers = followers;
        let mut followers = std::mem::take(&mut self.file_followers);
        followers.retain_mut(|follower| follower.tell(self, Self::files));
        self.file_followers = followers;
    }

    /// How far the messages of a chat are that the peer's phone has not
    /// confirmed, in the order in which they were written.
    fn progress(&self, id: &ConversationId) -> Vec<MessageProgress> {
        let (Some(chat), Some(line)) = (self.chats.get(id), self.lines.get(id)) else {
            return Vec::new();
        };
        let messages = line.unconfirmed().map(|message| MessageProgress {
            progress: match message.status.state {
                OutgoingState::Pending => self.on_this_phone(chat, &message),
                OutgoingState::FromBackup => match self.nothing_goes(chat) {
                    Some(error) => Progress::Failed(error),
                    None => Progress::Waits(WaitsFor::FromBackup),
                },
                // Not all of its files have left this phone.
                OutgoingState::Transferring if self.is_left(id, &message.id) => Progress::Waits(WaitsFor::PeerToAsk),
                OutgoingState::Transferring => Progress::Leaving,
                OutgoingState::Sent | OutgoingState::Delivered => Progress::Sent,
                OutgoingState::NotReceived => Progress::NotReceived,
            },
            id: message.id,
            paths: message.status.paths,
        });
        messages.collect()
    }

    /// Why no message goes in a chat, whatever comes.
    fn nothing_goes(&self, chat: &Chat) -> Option<UsirError> {
        if self.blocks.contains_key(&chat.peer) {
            return Some(peer_blocked());
        }
        let active = chat.require(ChatState::Active);
        active.and_then(|()| self.unless_suspended()).err()
    }

    /// What keeps a message on this phone.
    fn on_this_phone(&self, chat: &Chat, message: &Unconfirmed) -> Progress {
        if let Some(error) = self.nothing_goes(chat) {
            return Progress::Failed(error);
        }
        let (id, size, exception) = (chat.id(), message.largest_file, message.exception);
        let is_above = |limit: &u64| size > Some(*limit);
        if let Some(limit) = self.file_limit(&id, exception).filter(is_above) {
            return Progress::Failed(too_large(limit));
        }
        let obstacle = self.obstacle(chat, exception);
        let upload = Task::Upload(id.clone(), message.id.clone());
        let is_refused = || {
            let trouble = self.tasks.trouble(&upload);
            matches!(trouble, Some(Trouble::GivenUp(error)) if error.code == USIR_MEDIA_TOO_LARGE)
        };
        let may_take = chat.hides_ip().then(|| self.relay_limit_of(&id)).flatten();
        // The user need not say whether it goes through a server that does not
        // take it.
        if matches!(
            obstacle,
            None | Some(Progress::AsksForServer | Progress::Waits(WaitsFor::MyChoice))
        ) && !may_take.is_some_and(|limit| is_above(&limit))
            && ((self.deps.server_file_limit)().is_some_and(|limit| is_above(&limit)) || is_refused())
        {
            return Progress::Waits(WaitsFor::LargeFile);
        }
        obstacle.unwrap_or_else(|| match message.needs_upload {
            true => self.gets_on(&upload),
            false => self.gets_on(&Task::Post(id)),
        })
    }

    /// Why a message without a channel does not go through the server, where
    /// `exception` is what the user said to that: `None` when it does, and
    /// [`Progress::Leaving`] while that will only show in a moment.
    pub fn obstacle(&self, chat: &Chat, exception: Option<bool>) -> Option<Progress> {
        if let Some(error) = self.nothing_goes(chat) {
            return Some(Progress::Failed(error));
        }
        if chat.standing != Standing::Proceed {
            return Some(Progress::Waits(WaitsFor::PeerIdentity));
        }
        if !self.network.is_online() {
            return Some(Progress::Waits(WaitsFor::Network));
        }
        if self.settings_due || self.waits_for_channel(&chat.id()) {
            return Some(Progress::Leaving);
        }
        let no_phone = match self.phones_of(chat) {
            None => return Some(self.gets_on(&Task::FindPhones(chat.peer.clone()))),
            // The next one tells it.
            Some(phones) => phones.devices.is_empty(),
        };
        let peer_never = peer_never_server(chat).filter(|_| !no_phone);
        match (chat.policy.never_server, peer_never, exception) {
            (_, None, _) => Some(Progress::Waits(WaitsFor::PeerChoiceUnknown)),
            (true, Some(true), _) => Some(Progress::Waits(WaitsFor::BothChoices)),
            (false, Some(true), _) => Some(Progress::Waits(WaitsFor::PeerChoice)),
            (true, Some(false), None) => Some(Progress::AsksForServer),
            (true, Some(false), Some(false)) => Some(Progress::Waits(WaitsFor::MyChoice)),
            // Until the server has the room again.
            (true, Some(false), Some(true)) | (false, Some(false), _) => {
                chat.room_lost.as_ref().map(|_| Progress::Waits(WaitsFor::Network))
            }
        }
    }

    /// How a message gets on that waits for `task`.
    fn gets_on(&self, task: &Task) -> Progress {
        match self.tasks.trouble(task) {
            None => Progress::Leaving,
            Some(Trouble::NoAnswer) => Progress::Waits(WaitsFor::Network),
            Some(Trouble::GivenUp(error)) => Progress::Failed(error.clone()),
        }
    }
}
