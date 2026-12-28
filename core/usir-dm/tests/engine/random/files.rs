// SPDX-License-Identifier: AGPL-3.0-only

//! Files in the property tests: messages with files among the others, users
//! who ask for them, stop them and clear them, and channels that break in the
//! middle.
//!
//! Along the way:
//!
//! - a phone has as the file of a message only what its writer sent;
//! - no phone gets a receipt for a message before the other one has had its
//!   files, or was told that they do not come;
//! - the writer's phone keeps the files until then, even if its user clears
//!   them;
//! - a large file comes only once the user asks for it, and no file goes
//!   through relays that do not take it, nor through the server;
//! - the app hears of every file that is to come or did not, and why.
//!
//! Once everything works again and the users ask for whatever they lack,
//! every file is there that the phone of its writer still has.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::sample::Index;
use usir_dm::codes;
use usir_dm::delivery::{OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{ChatState, FileState};
use usir_dm::view::ChatView;
use usir_testkit::transport::LoopbackLink;
use usir_types::archive::MessageRecord;
use usir_types::{Archive, ConversationId, FileId, MessageId, UserId};

use super::{Run, Sent, peer_of, phone};
use crate::files::{self, Attached};
use crate::world::FollowingFiles;

/// How large a file the relay of the second user's server takes, in bytes.
/// The others take any that is in these tests.
const RELAY_LIMIT: u64 = 1 << 20;

/// The files of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// An image with a small version.
    Image,
    /// A document that is on its way for some time.
    Document,
    /// One so large that the user has to ask for it. The phone of its writer
    /// has it no longer.
    Large,
    /// One that is not what the message says.
    Wrong,
}

#[derive(Clone, Debug)]
pub(super) enum FileOp {
    Send(usize, Index, Kind),
    /// The user asks for the files of a message that the peer wrote.
    Download(usize, Index, Index),
    /// Or does without them for now.
    Cancel(usize, Index, Index),
    /// The user clears the files of a chat.
    Clear(usize, Index),
    /// The network between the first two goes away for a moment.
    Cut,
}

pub(super) fn op() -> impl Strategy<Value = FileOp> {
    let chat = || (phone(), any::<Index>());
    let kind = prop_oneof![
        4 => Just(Kind::Image),
        4 => Just(Kind::Document),
        1 => Just(Kind::Large),
        1 => Just(Kind::Wrong),
    ];
    prop_oneof![
        8 => (chat(), kind).prop_map(|((i, chat), kind)| FileOp::Send(i, chat, kind)),
        3 => (chat(), any::<Index>()).prop_map(|((i, chat), message)| FileOp::Download(i, chat, message)),
        2 => (chat(), any::<Index>()).prop_map(|((i, chat), message)| FileOp::Cancel(i, chat, message)),
        2 => chat().prop_map(|(i, chat)| FileOp::Clear(i, chat)),
        4 => Just(FileOp::Cut),
    ]
}

/// What the test knows about the files.
#[derive(Default)]
pub(super) struct Known {
    /// What came with the messages.
    attached: BTreeMap<MessageId, (Kind, Attached)>,
    /// The messages of others of which each phone has had all files.
    arrived: [BTreeSet<MessageId>; 3],
    /// Those whose files its user asked for.
    wanted: [BTreeSet<MessageId>; 3],
    /// The files of each phone that the test has looked into.
    seen: [BTreeSet<FileId>; 3],
    /// The messages whose writer has another phone since, which has none of
    /// their files.
    left_behind: BTreeSet<MessageId>,
    /// The chat whose files each app follows.
    followed: [Option<(ConversationId, FollowingFiles)>; 3],
}

impl Known {
    pub fn is_attached(&self, message: &MessageId) -> bool {
        self.attached.contains_key(message)
    }

    /// Whether phone `i` can have confirmed a message by now.
    pub fn can_be_confirmed(&self, i: usize, message: &MessageId) -> bool {
        let Some((kind, _)) = self.attached.get(message) else {
            return true;
        };
        match kind {
            Kind::Image | Kind::Document => self.arrived[i].contains(message) || self.left_behind.contains(message),
            Kind::Large => self.wanted[i].contains(message),
            Kind::Wrong => true,
        }
    }

    pub fn restarted(&mut self, i: usize) {
        self.followed[i] = None;
    }

    /// User `i`, who wrote `own`, has another phone, without the files.
    pub fn moved<'a>(&mut self, i: usize, own: impl Iterator<Item = &'a MessageId>) {
        let own = own.filter(|message| self.attached.contains_key(message));
        self.left_behind.extend(own.cloned());
        self.seen[i].clear();
        self.followed[i] = None;
    }
}

impl Run {
    pub(super) fn set_relay_limits(&mut self) {
        self.world.set_relay_limit(&self.phones[1], RELAY_LIMIT);
    }

    /// Whether the relays between user `i` and `peer` do not take a file of so
    /// many bytes.
    fn is_too_large(&self, i: usize, peer: &UserId, size: u64) -> bool {
        let limited = &self.phones[1].user;
        size > RELAY_LIMIT && (self.phones[i].user == *limited || peer == limited)
    }

    /// The same for the files of a message in `chat`, which is one of user
    /// `i`.
    pub(super) fn has_too_large_a_file(&self, i: usize, chat: &ChatView, message: &MessageId) -> bool {
        let attached = self.known.attached.get(message);
        attached.is_some_and(|(_, attached)| self.is_too_large(i, peer_of(chat), attached.largest()))
    }

    pub(super) fn step_files(&mut self, op: FileOp) {
        match op {
            FileOp::Send(i, index, kind) => {
                if let Some(chat) = self.pick_active(i, index) {
                    self.attach(i, &chat, kind);
                }
            }
            FileOp::Download(i, index, message) => {
                if let Some((chat, message)) = self.pick_attached(i, index, message) {
                    self.known.wanted[i].insert(message.clone());
                    let result = files::download(&mut self.world, &self.phones[i], &chat, &message);
                    assert!(result.is_ok() || self.full[i], "{result:?}");
                }
            }
            FileOp::Cancel(i, index, message) => {
                if let Some((chat, message)) = self.pick_attached(i, index, message) {
                    let result = files::cancel(&mut self.world, &self.phones[i], &chat, &message);
                    assert!(result.is_ok() || self.full[i], "{result:?}");
                }
            }
            FileOp::Clear(i, index) => {
                if let Some(chat) = self.pick(i, index).filter(|_| !self.full[i]) {
                    files::clear(&mut self.world, &self.phones[i], &chat.id);
                }
            }
            FileOp::Cut => {
                for link in self.world.channels_between(&self.phones[0], &self.phones[1]) {
                    link.disconnect();
                }
                self.world.run();
            }
        }
    }

    /// The user of phone `i` sends a message with files.
    fn attach(&mut self, i: usize, chat: &ChatView, kind: Kind) {
        if self.full[i] {
            // The app cannot take them in.
            return;
        }
        self.written += 1;
        let text = format!("message {}", self.written);
        let attached = match kind {
            Kind::Image => Attached::image(70 << 10, 5 << 10),
            Kind::Document | Kind::Wrong => Attached::document(3 << 20),
            Kind::Large => Attached::claims(21 << 20),
        };
        let mut attached = attached.of(&text);
        if kind == Kind::Wrong {
            attached.spoil();
        }
        match files::send(&mut self.world, &self.phones[i], &chat.id, &attached) {
            Ok(id) => {
                self.texts.insert(id.clone(), text.clone());
                self.known.attached.insert(id.clone(), (kind, attached));
                let (by, chat) = (i, chat.id.clone());
                self.sent.insert(text, Sent { by, chat, id });
            }
            Err(error) if error.code == codes::FILE_TOO_LARGE => {
                assert!(self.is_too_large(i, peer_of(chat), attached.largest()), "{error}");
            }
            Err(error) => assert!(chat.blocked || self.phones[i].suspended, "{error}"),
        }
    }

    /// A message with files that the peer wrote in an active chat of phone
    /// `i`.
    fn pick_attached(&mut self, i: usize, chat: Index, message: Index) -> Option<(ConversationId, MessageId)> {
        let chat = self.pick_active(i, chat)?;
        let messages = self.attached_to(i, &chat);
        (!messages.is_empty()).then(|| (chat.id, message.get(&messages).clone()))
    }

    /// All of them.
    fn attached_to(&mut self, i: usize, chat: &ChatView) -> Vec<MessageId> {
        let messages = self.world.archived(&self.phones[i], &chat.id).into_iter();
        let of_peer = messages.filter(|message| message.sender == *peer_of(chat) && message.recalled_by().is_none());
        let ids = of_peer.map(|message| message.id);
        ids.filter(|id| self.known.is_attached(id)).collect()
    }

    /// The users ask for every file that they lack.
    pub(super) fn ask_for_all(&mut self) {
        for i in 0..self.phones.len() {
            for chat in self.phones[i].chats() {
                if chat.state != ChatState::Active {
                    continue;
                }
                for message in self.attached_to(i, &chat) {
                    self.known.wanted[i].insert(message.clone());
                    files::download(&mut self.world, &self.phones[i], &chat.id, &message).unwrap();
                }
            }
        }
    }

    /// Phone `i` has as the files of the messages what their writers sent.
    /// Notes of which messages it has all of them.
    pub(super) fn check_file_contents(&mut self, i: usize) {
        for chat in self.phones[i].chats() {
            for message in self.world.archived(&self.phones[i], &chat.id) {
                if self.known.is_attached(&message.id) {
                    self.look_into_files(i, &message);
                }
            }
        }
    }

    fn look_into_files(&mut self, i: usize, message: &MessageRecord) {
        let (kind, attached) = &self.known.attached[&message.id];
        let (phone, chat) = (&self.phones[i], &message.conversation);
        let complete = files::complete(&mut self.world, phone, chat, &message.id);
        if message.sender != phone.user {
            assert!(
                complete.is_empty() || matches!(kind, Kind::Image | Kind::Document),
                "{} has a file that is not what the message says",
                phone.user
            );
            if complete.keys().eq(attached.files.keys()) {
                self.known.arrived[i].insert(message.id.clone());
            }
        }
        for (role, id) in complete {
            if self.known.seen[i].insert(id.clone()) {
                let disk = phone.disk.clone();
                let bytes = self
                    .world
                    .call(async move { disk.open_file(&id).await.unwrap().read_at(0, usize::MAX).await.unwrap() });
                assert!(bytes == attached.files[&role], "{} has another file", phone.user);
            }
        }
    }

    /// Phone `i` still has the files of its own message, which the peer has
    /// not confirmed, and they went only where they may.
    pub(super) fn check_own_files(&mut self, i: usize, chat: &ChatView, message: &MessageId, status: &OutgoingStatus) {
        let Some((_, attached)) = self.known.attached.get(message) else {
            return;
        };
        let phone = &self.phones[i];
        assert!(
            !status.paths.contains(&Path::Server),
            "{} gives files to the server",
            phone.user
        );
        assert!(
            !status.paths.contains(&Path::Relayed) || !self.has_too_large_a_file(i, chat, message),
            "{} gives a relay more than it takes",
            phone.user
        );
        let waits = chat.state == ChatState::Active && status.state != OutgoingState::Delivered;
        if waits && !self.known.left_behind.contains(message) {
            let complete = files::complete(&mut self.world, phone, &chat.id, message);
            assert!(
                complete.keys().eq(attached.files.keys()),
                "{} lost files that the peer has not got",
                phone.user
            );
        }
    }

    /// What the app of phone `i` shows of the files of a chat fits what the
    /// two phones have.
    pub(super) fn check_file_states(&mut self, i: usize, chat: &ChatView) {
        let peer = self.place(peer_of(chat));
        let (phone, other) = (&self.phones[i], &self.phones[peer]);
        // It may not have noticed yet that nothing comes through.
        let links = self.world.p2p.links_between(&phone.target(), &other.target());
        let is_connected = links.iter().any(LoopbackLink::is_open);
        let shown = self.world.follow_files(phone, &chat.id).files();
        for (message, state) in shown {
            let (kind, attached) = &self.known.attached[&message];
            let fits = match &state {
                // It takes in nothing more, not even that the channel ended,
                // before it has written down what it knows.
                FileState::Coming => is_connected || self.was_full[i],
                FileState::Paused => true,
                FileState::Failed(error) if error.code == usir_types::content::codes::NOT_AS_SENT => {
                    *kind == Kind::Wrong
                }
                FileState::Failed(_) => self.was_full[i],
                FileState::Gone => {
                    let left = files::complete(&mut self.world, other, &chat.id, &message);
                    *kind == Kind::Large || !left.keys().eq(attached.files.keys()) || chat.state != ChatState::Active
                }
            };
            assert!(fits, "{} shows {state:?} for a file: {kind:?}", phone.user);
            assert!(
                *kind != Kind::Large || self.known.wanted[i].contains(&message),
                "{} gets a large file that nobody asked for",
                phone.user
            );
        }
    }

    /// The app of phone `i` heard of every change of the files that it
    /// follows. It follows those of the chat that was on its screen last.
    pub(super) fn check_followed_files(&mut self, i: usize) {
        let Some((id, followed)) = self.known.followed[i].as_mut() else {
            return;
        };
        let mut now = self.world.follow_files(&self.phones[i], id);
        assert_eq!(followed.is_over(), now.is_over(), "{id}");
        if !now.is_over() {
            assert_eq!(followed.files(), now.files(), "{id}");
        }
    }

    pub(super) fn follow_files_of(&mut self, i: usize, chat: &ConversationId) {
        let followed = self.world.follow_files(&self.phones[i], chat);
        self.known.followed[i] = Some((chat.clone(), followed));
    }

    /// Phone `i` has every file of the peer's messages in a chat that the
    /// phone of the peer still has.
    pub(super) fn check_files_there(&mut self, i: usize, chat: &ChatView) {
        let peer = self.place(peer_of(chat));
        for message in self.attached_to(i, chat) {
            let (kind, attached) = &self.known.attached[&message];
            if !matches!(kind, Kind::Image | Kind::Document) {
                continue;
            }
            let [here, there] =
                [i, peer].map(|i| files::complete(&mut self.world, &self.phones[i], &chat.id, &message));
            assert!(
                here.keys().eq(attached.files.keys()) || !there.keys().eq(attached.files.keys()),
                "{} lacks a file that {} has",
                self.phones[i].user,
                self.phones[peer].user
            );
        }
    }

    /// Nothing is left of files that came to nothing.
    pub(super) fn check_no_files_left(&self) {
        for phone in &self.phones {
            assert_eq!(phone.disk.archive.files_of_nobody(), 0, "{}", phone.user);
        }
    }
}
