// SPDX-License-Identifier: AGPL-3.0-only

//! How far the messages of this side are, for the app: on their way, or what
//! they wait for. The [`Delivery`] of a chat knows where each message is, and
//! the engine what keeps those that are still on this phone.

use std::collections::{BTreeMap, BTreeSet};

use futures::channel::mpsc;
use usir_types::{ConversationId, MessageId, UsirError};

#[cfg(doc)]
use super::Engine;
use super::calls::peer_blocked;
use super::files::{FileState, too_large};
use super::messages::{may_use_server, peer_never_server};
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
    /// again.
    Failed(UsirError),
}

/// What a message waits for on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// The network, or an answer of the user's own server.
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
        let limit = line.file_limit();
        let messages = line.unconfirmed().map(|message| MessageProgress {
            progress: match message.status.state {
                OutgoingState::Pending => {
                    let is_too_large =
                        |limit: &u64| message.largest_file > Some(*limit) && !may_use_server(chat, message.exception);
                    match limit.filter(is_too_large) {
                        Some(limit) => Progress::Failed(too_large(limit)),
                        None => self.on_this_phone(chat, &message),
                    }
                }
                OutgoingState::FromBackup => match self.nothing_goes(chat) {
                    Some(error) => Progress::Failed(error),
                    None => Progress::Waits(WaitsFor::FromBackup),
                },
                // Not all of its files have left this phone.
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
        let id = chat.id();
        if let Some(error) = self.nothing_goes(chat) {
            return Progress::Failed(error);
        }
        if chat.standing != Standing::Proceed {
            return Progress::Waits(WaitsFor::PeerIdentity);
        }
        if !self.network.is_online() {
            return Progress::Waits(WaitsFor::Network);
        }
        if self.settings_due || self.waits_for_channel(&id) {
            return Progress::Leaving;
        }
        let no_phone = match self.phones_of(chat) {
            None => return self.gets_on(&Task::FindPhones(chat.peer.clone())),
            // The next one tells it.
            Some(phones) => phones.devices.is_empty(),
        };
        let peer_never = peer_never_server(chat).filter(|_| !no_phone);
        match (chat.policy.never_server, peer_never, message.exception) {
            (_, None, _) => Progress::Waits(WaitsFor::PeerChoiceUnknown),
            (true, Some(true), _) => Progress::Waits(WaitsFor::BothChoices),
            (false, Some(true), _) => Progress::Waits(WaitsFor::PeerChoice),
            (true, Some(false), None) => Progress::AsksForServer,
            (true, Some(false), Some(false)) => Progress::Waits(WaitsFor::MyChoice),
            (true, Some(false), Some(true)) | (false, Some(false), _) => self.gets_on(&match message.needs_upload {
                true => Task::Upload(id, message.id.clone()),
                false => Task::Post(id),
            }),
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
