// SPDX-License-Identifier: AGPL-3.0-only

//! Files in the property tests: messages with files among the others, users
//! who ask for them, stop them and clear them, channels that break in the
//! middle or on which files take long, and a server that does not take every
//! file or is slow with them.
//!
//! Along the way:
//!
//! - a phone has as the file of a message only what its writer sent;
//! - no phone gets a receipt for a message before the other one has had its
//!   files, or was told that they do not come, unless the message came
//!   through the server;
//! - the writer's phone keeps the files until then, even if its user clears
//!   them;
//! - over a channel, a large file comes only once the user asks for it, and
//!   no file goes through relays that do not take it;
//! - nothing comes from the server for a message that came only through it,
//!   until the user asks for it;
//! - none is on its way to the server whose message may not go there, and no
//!   message goes there before its files;
//! - the app hears of every file that is to come or did not, and why.
//!
//! Once everything works again:
//!
//! - every file is there that the users ask for and the phone of its writer
//!   still has;
//! - one goes through the server when the phones do not meet;
//! - the server has no file that no message shows, and no phone has anything
//!   left to tell it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::Value;
use usir_dm::codes;
use usir_dm::delivery::{OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{ChatState, FileState};
use usir_dm::view::ChatView;
use usir_testkit::transport::{FakeP2pConfig, LinkConditions, LoopbackLink};
use usir_types::archive::{FileOwner, FileRecord, FileRole, MessageRecord};
use usir_types::media::MediaUri;
use usir_types::{Archive, ConversationId, FileId, MessageId, Result, UserId};

use super::{Run, Sent, peer_of, phone};
use crate::files::{self, Attached};
use crate::world::{Begun, FollowingFiles};
use crate::{downloads, uploads};

/// How large a file the relay of the second user's server takes, in bytes.
/// The others take any that is in these tests.
const RELAY_LIMIT: u64 = 1 << 20;

/// How large a file the server takes when it does not take all of them.
const SERVER_LIMIT: u64 = 2 << 20;

/// What it takes otherwise.
const LARGEST: u64 = 100 << 20;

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
    /// The user asks for the files of a message.
    Download(usize, Index, Index),
    /// Or does without them for now.
    Cancel(usize, Index, Index),
    /// The app shows a message with an image in a list.
    Look(usize, Index, Index),
    /// The user clears the files of a chat.
    Clear(usize, Index),
    /// The first two both have the app open for a moment.
    Meet,
    /// The network between them goes away for a moment.
    Cut,
    /// From now on the server takes small files only, or all of them.
    Limit(bool),
    /// From now on files stop on their way to the server and from it, or they
    /// go on.
    Stop(bool),
    /// How many KiB of files go in a second from now on: on the channels, and
    /// to the servers and from there. `None` when they take no time.
    Speeds(Option<u64>, Option<u64>),
    /// The first two both have the app open for so many seconds, and nothing
    /// keeps what they write from getting to the other.
    Stay(u64),
}

pub(super) fn op() -> impl Strategy<Value = FileOp> {
    let chat = || (phone(), any::<Index>());
    let kind = prop_oneof![
        4 => Just(Kind::Image),
        4 => Just(Kind::Document),
        1 => Just(Kind::Large),
        1 => Just(Kind::Wrong),
    ];
    let on_channel = prop::sample::select(vec![None, Some(0), Some(10), Some(20), Some(40)]);
    let to_server = prop::sample::select(vec![None, Some(5), Some(20), Some(60), Some(300)]);
    let speeds = (on_channel, to_server).prop_map(|(channel, server)| FileOp::Speeds(channel, server));
    prop_oneof![
        12 => (chat(), kind).prop_map(|((i, chat), kind)| FileOp::Send(i, chat, kind)),
        6 => (chat(), any::<Index>()).prop_map(|((i, chat), message)| FileOp::Download(i, chat, message)),
        2 => (chat(), any::<Index>()).prop_map(|((i, chat), message)| FileOp::Cancel(i, chat, message)),
        2 => (chat(), any::<Index>()).prop_map(|((i, chat), message)| FileOp::Look(i, chat, message)),
        2 => chat().prop_map(|(i, chat)| FileOp::Clear(i, chat)),
        3 => Just(FileOp::Meet),
        4 => Just(FileOp::Cut),
        1 => any::<bool>().prop_map(FileOp::Limit),
        3 => any::<bool>().prop_map(FileOp::Stop),
        4 => speeds,
        3 => prop::sample::select(vec![5, 20, 60, 150]).prop_map(FileOp::Stay),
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
    /// Those whose files its user once did without.
    stopped: [BTreeSet<MessageId>; 3],
    /// The files of each phone that the test has looked into.
    seen: [BTreeSet<FileId>; 3],
    /// The messages of others that came to each phone through the server.
    from_server: [BTreeSet<MessageId>; 3],
    /// Where the files of each message were on the server when a phone gave
    /// it that message.
    places: BTreeMap<MessageId, BTreeSet<MediaUri>>,
    /// Those whose writer asked for a file that the phone had no longer.
    brought_back: BTreeSet<MessageId>,
    /// What the lists of the apps wait for.
    looks: Vec<Begun<Result<()>>>,
    /// Whether the server takes no large files now.
    is_limited: bool,
    /// How many bytes of files go in a second on the channels.
    pub speed: Option<u64>,
    /// The messages whose writer has another phone since, which has none of
    /// their files, or has nothing of them any more.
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
        if self.from_server[i].contains(message) {
            return true;
        }
        match kind {
            Kind::Image | Kind::Document => self.arrived[i].contains(message) || self.left_behind.contains(message),
            Kind::Large => self.wanted[i].contains(message),
            Kind::Wrong => true,
        }
    }

    /// Whether the phone of its writer may have the files of a message no
    /// longer.
    pub fn is_left_behind(&self, message: &MessageId) -> bool {
        self.left_behind.contains(message)
    }

    pub fn restarted(&mut self, i: usize) {
        self.followed[i] = None;
    }

    /// Its writer took `message` back before anything of it had left the
    /// phone, which has nothing of it any more. When a backup brings it back,
    /// that is without the files.
    pub fn is_gone(&mut self, message: &MessageId) {
        if self.is_attached(message) {
            self.left_behind.insert(message.clone());
        }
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

    /// From now on the server takes small files only, or all of them.
    fn limit_files(&mut self, on: bool) {
        self.known.is_limited = on;
        self.world.set_file_limit(if on { SERVER_LIMIT } else { LARGEST });
    }

    /// How many KiB of files go in a second from now on.
    fn set_speeds(&mut self, on_channel: Option<u64>, to_server: Option<u64>) {
        let in_bytes = |speed: Option<u64>| speed.map(|speed| speed << 10);
        self.known.speed = in_bytes(on_channel);
        self.world.p2p.set_config(FakeP2pConfig {
            file_speed: self.known.speed,
            ..self.world.p2p.config()
        });
        for phone in &self.phones {
            for link in self.world.channels(phone) {
                link.set_conditions(LinkConditions {
                    speed: self.known.speed,
                    ..link.conditions()
                });
            }
            let clock = Arc::new(self.world.clock.clone());
            phone.network.set_file_speed(in_bytes(to_server), clock);
        }
    }

    /// The server takes every file and gives it out, and nothing takes long.
    pub(super) fn heal_files(&mut self) {
        self.limit_files(false);
        self.set_speeds(None, None);
        self.world.server.stop_files_after(None);
        self.world.run();
    }

    /// The first two both have the app open for a moment.
    fn open_both(&mut self) {
        for i in 0..2 {
            self.shown[i] = true;
            self.world.show_app(&self.phones[i], true);
        }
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
                if let Some(message) = self.pick_attached(i, index, message) {
                    let result = self.download(i, &message);
                    assert!(result.is_ok() || self.full[i], "{result:?}");
                }
            }
            FileOp::Cancel(i, index, message) => {
                if let Some(message) = self.pick_attached(i, index, message) {
                    self.known.stopped[i].insert(message.id.clone());
                    let (phone, chat) = (&self.phones[i], &message.conversation);
                    let result = files::cancel(&mut self.world, phone, chat, &message.id);
                    assert!(result.is_ok() || self.full[i], "{result:?}");
                }
            }
            FileOp::Look(i, index, message) => {
                if let Some(message) = self.pick_attached(i, index, message) {
                    let (phone, chat) = (&self.phones[i], &message.conversation);
                    let looks = downloads::small(&mut self.world, phone, chat, &message.id);
                    self.known.looks.push(looks);
                }
            }
            FileOp::Clear(i, index) => {
                if let Some(chat) = self.pick(i, index).filter(|_| !self.full[i]) {
                    files::clear(&mut self.world, &self.phones[i], &chat.id);
                }
            }
            FileOp::Meet => {
                self.open_both();
                for _ in 0..3 {
                    self.sync_all();
                    self.world.pass(Duration::from_secs(1));
                }
            }
            FileOp::Cut => {
                for link in self.world.channels_between(&self.phones[0], &self.phones[1]) {
                    link.disconnect();
                }
                self.world.run();
            }
            FileOp::Speeds(on_channel, to_server) => self.set_speeds(on_channel, to_server),
            FileOp::Stay(seconds) => {
                self.open_both();
                for _ in 0..seconds {
                    self.world.pass(Duration::from_secs(1));
                    self.sync_all();
                }
            }
            FileOp::Limit(on) => self.limit_files(on),
            FileOp::Stop(on) => {
                self.world.server.stop_files_after(on.then_some(2));
                self.world.run();
            }
        }
    }

    /// The user of phone `i` asks for the file of a message.
    fn download(&mut self, i: usize, message: &MessageRecord) -> Result<()> {
        let is_own = message.sender == self.phones[i].user;
        let asked = match is_own {
            true => &mut self.known.brought_back,
            false => &mut self.known.wanted[i],
        };
        asked.insert(message.id.clone());
        files::download(&mut self.world, &self.phones[i], &message.conversation, &message.id)
    }

    /// The user of phone `i` sends an image.
    pub(super) fn attach_an_image(&mut self, i: usize, chat: &ChatView) -> Option<MessageId> {
        self.attach(i, chat, Kind::Image)
    }

    /// The user of phone `i` sends a message with files.
    fn attach(&mut self, i: usize, chat: &ChatView, kind: Kind) -> Option<MessageId> {
        if self.full[i] {
            // The app cannot take them in.
            return None;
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
                self.sent.insert(
                    text,
                    Sent {
                        by,
                        chat,
                        id: id.clone(),
                    },
                );
                return Some(id);
            }
            Err(error) if error.code == codes::FILE_TOO_LARGE => {
                assert!(self.is_too_large(i, peer_of(chat), attached.largest()), "{error}");
                let takes_it = !self.known.is_limited || attached.largest() <= SERVER_LIMIT;
                let is_let = self.lets_through(i, chat, None) && chat.alerts.is_empty();
                assert!(!(takes_it && is_let), "{error}");
            }
            Err(error) => assert!(chat.blocked || self.phones[i].suspended, "{error}"),
        }
        None
    }

    /// Whether a message in a chat of phone `i` may go through the server, as
    /// far as the app shows.
    fn lets_through(&self, i: usize, chat: &ChatView, message: Option<&MessageId>) -> bool {
        let settings = &chat.settings;
        let is_exception = message.is_some_and(|message| self.allowed[i].contains_key(message));
        let is_active = chat.state == ChatState::Active && !chat.blocked && !self.phones[i].suspended;
        is_active && settings.peer_never_server == Some(false) && (!settings.never_server_on || is_exception)
    }

    /// Before phone `i` gives the server a message, the files of that are
    /// there. It may let go of them afterwards, when a channel took the
    /// message after all.
    pub(super) fn check_posted_files(&mut self, i: usize) {
        let phone = &self.phones[i];
        let (early, posted) = (phone.network.take_early(), phone.network.take_messages());
        assert!(early.is_empty(), "{} posts {early:?} before the files", phone.user);
        for content in posted {
            self.note_places(&content);
        }
    }

    /// Notes where a message that a phone gave to the server shows its files.
    fn note_places(&mut self, content: &Value) {
        let id = MessageId::new(content["org.usir.dm"]["id"].as_str().expect("the ID of the message"));
        let Some((_, attached)) = self.known.attached.get(&id) else {
            return;
        };
        let places = attached.files.keys().map(|role| match role {
            FileRole::Small => &content["info"]["thumbnail_file"],
            _ => &content["file"],
        });
        let known = self.known.places.entry(id).or_default();
        known.extend(places.map(uploads::uri_in));
    }

    /// A message with files in a chat of phone `i`.
    fn pick_attached(&mut self, i: usize, chat: Index, message: Index) -> Option<MessageRecord> {
        let chat = self.pick(i, chat)?;
        let messages = self.attached_in(i, &chat.id);
        (!messages.is_empty()).then(|| message.get(&messages).clone())
    }

    /// All of them.
    fn attached_in(&mut self, i: usize, chat: &ConversationId) -> Vec<MessageRecord> {
        let mut messages = self.world.archived(&self.phones[i], chat);
        messages.retain(|message| self.known.is_attached(&message.id) && message.recalled_by().is_none());
        messages
    }

    /// Those that the peer wrote.
    fn attached_to(&mut self, i: usize, chat: &ChatView) -> Vec<MessageRecord> {
        let mut messages = self.attached_in(i, &chat.id);
        messages.retain(|message| message.sender == *peer_of(chat));
        messages
    }

    /// The users ask for every file that they lack and the peer can give, and
    /// once more for those that did not come.
    pub(super) fn ask_for_all(&mut self) {
        for i in 0..self.phones.len() {
            for chat in self.phones[i].chats() {
                let mut asked = match chat.state {
                    ChatState::Active => self.attached_to(i, &chat),
                    _ => Vec::new(),
                };
                let files = self.world.follow_files(&self.phones[i], &chat.id).files();
                let has_failed = |message: &MessageRecord| {
                    let is_asked = asked.iter().any(|asked| asked.id == message.id);
                    !is_asked && matches!(files.get(&message.id), Some(FileState::Failed(_)))
                };
                let mut others = self.attached_in(i, &chat.id);
                others.retain(has_failed);
                asked.append(&mut others);
                for message in asked {
                    self.download(i, &message).unwrap();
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
        let place = message.content.get("file");
        if let Some(place) = place {
            let places = self.known.places.get(&message.id);
            assert!(
                places.is_some_and(|places| places.contains(&uploads::uri_in(place))),
                "{} has another place for a file",
                phone.user
            );
        }
        if message.sender != phone.user {
            // Nobody but the phone of the writer says what is on the server.
            assert!(
                complete.is_empty() || matches!(kind, Kind::Image | Kind::Document) || place.is_some(),
                "{} has a file that is not what the message says",
                phone.user
            );
            if place.is_some() {
                self.known.from_server[i].insert(message.id.clone());
            }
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
        // An app shows less than its engine knows when there was no room to
        // write it down.
        let leaves = uploads::is_leaving(phone, &chat.id, message) && !self.was_full[i];
        assert!(
            !leaves || self.lets_through(i, chat, Some(message)),
            "{} gives files to the server that are to stay off it",
            phone.user
        );
        assert!(
            !status.paths.contains(&Path::Relayed) || !self.has_too_large_a_file(i, chat, message),
            "{} gives a relay more than it takes",
            phone.user
        );
        let peer = self.place(peer_of(chat));
        let is_known = |some: &BTreeSet<MessageId>| some.contains(message);
        if !status.paths.iter().any(|path| *path != Path::Server)
            && !is_known(&self.known.left_behind)
            && !is_known(&self.known.wanted[peer])
        {
            let there = files::records(&mut self.world, &self.phones[peer], &chat.id, message);
            let is_small = |file: &FileRecord| {
                matches!(
                    file.owner,
                    FileOwner::Message {
                        role: FileRole::Small,
                        ..
                    }
                )
            };
            assert!(
                there.iter().all(is_small),
                "{} gets a file from the server that nobody asked for",
                self.phones[peer].user
            );
        }
        let phone = &self.phones[i];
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

    /// Whether there is a channel for a chat of phone `i`. The phones may not
    /// have noticed yet that nothing comes through any more.
    fn is_connected(&self, i: usize, chat: &ChatView) -> bool {
        let peer = self.place(peer_of(chat));
        let [own, other] = [i, peer].map(|i| self.phones[i].target());
        let links = self.world.p2p.links_between(&own, &other);
        links.iter().any(LoopbackLink::is_open)
    }

    /// Whether a message of phone `i` may be with the peer, whose user has yet
    /// to ask for its file.
    pub(super) fn is_for_the_peer_to_ask(&self, i: usize, chat: &ChatView, message: &MessageId) -> bool {
        let peer = self.place(peer_of(chat));
        let attached = self.known.attached.get(message);
        let does_not_come = attached.is_some_and(|(kind, _)| *kind == Kind::Large)
            || self.known.stopped[peer].contains(message)
            || self.was_full[peer];
        does_not_come && (self.is_connected(i, chat) || self.was_full[i])
    }

    /// What the app of phone `i` shows of the files of a chat fits what the
    /// two phones have.
    pub(super) fn check_file_states(&mut self, i: usize, chat: &ChatView) {
        let is_connected = self.is_connected(i, chat);
        let (phone, other) = (&self.phones[i], &self.phones[self.place(peer_of(chat))]);
        let mut shown = self.world.follow_files(phone, &chat.id).files();
        if shown.is_empty() {
            return;
        }
        for message in self.world.archived(phone, &chat.id) {
            let Some(state) = shown.remove(&message.id) else {
                continue;
            };
            let (kind, attached) = &self.known.attached[&message.id];
            let is_own = message.sender == phone.user;
            let place = message.content.get("file");
            let fits = match &state {
                // It takes in nothing more, not even that the channel ended,
                // before it has written down what it knows.
                FileState::Coming => (is_connected && !is_own) || place.is_some() || self.was_full[i],
                FileState::Paused => !is_own,
                FileState::Failed(error) if error.code == usir_types::content::codes::NOT_AS_SENT => {
                    *kind == Kind::Wrong
                }
                FileState::Failed(_) => place.is_some() || self.was_full[i],
                FileState::Gone => {
                    let is_on_server = place.is_some_and(|place| uploads::is_there(&self.world, place));
                    let left = files::complete(&mut self.world, other, &chat.id, &message.id);
                    let was_there =
                        left.keys().eq(attached.files.keys()) && !self.known.brought_back.contains(&message.id);
                    let peer_has_it = !is_own && was_there && *kind != Kind::Large && chat.state == ChatState::Active;
                    !is_on_server && !peer_has_it
                }
            };
            assert!(fits, "{} shows {state:?} for a file: {kind:?}", phone.user);
            let asked = [&self.known.wanted[i], &self.known.brought_back];
            assert!(
                *kind != Kind::Large || asked.iter().any(|asked| asked.contains(&message.id)),
                "{} gets a large file that nobody asked for",
                phone.user
            );
        }
        // Those that it could not write down.
        assert!(shown.is_empty() || self.was_full[i], "{shown:?}");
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
    /// phone of the peer still has. The app gets the small version of an image
    /// that is on the server when it shows it.
    pub(super) fn check_files_there(&mut self, i: usize, chat: &ChatView) {
        let peer = self.place(peer_of(chat));
        for message in self.attached_to(i, chat).into_iter().map(|message| message.id) {
            let (kind, attached) = &self.known.attached[&message];
            if !matches!(kind, Kind::Image | Kind::Document) {
                continue;
            }
            let [here, there] =
                [i, peer].map(|i| files::complete(&mut self.world, &self.phones[i], &chat.id, &message));
            let is_on_server = self.known.from_server[i].contains(&message);
            let mut roles = attached.files.keys();
            let has_all = roles.all(|role| here.contains_key(role) || (is_on_server && *role == FileRole::Small));
            assert!(
                has_all || !there.keys().eq(attached.files.keys()),
                "{} lacks a file that {} has",
                self.phones[i].user,
                self.phones[peer].user
            );
        }
    }

    /// Phone `i` gets the files from the server that are still there. Those of
    /// `last` are.
    pub(super) fn fetch_from_server(&mut self, i: usize, chat: &ChatView, last: &BTreeSet<MessageId>) {
        for message in self.attached_to(i, chat) {
            let place = message.content.get("file");
            let is_there = place.is_some_and(|place| uploads::is_there(&self.world, place));
            assert!(is_there || !last.contains(&message.id), "{} is not there", message.id);
            if !is_there {
                continue;
            }
            self.download(i, &message).unwrap();
            let complete = files::complete(&mut self.world, &self.phones[i], &chat.id, &message.id);
            let has_it = complete.keys().any(|role| *role != FileRole::Small);
            assert!(has_it, "{} lacks a file that the server has", self.phones[i].user);
        }
    }

    /// Nothing is left of files that came to nothing: on no phone, and not on
    /// the server. No list waits any more.
    pub(super) fn check_no_files_left(&mut self) {
        for looks in std::mem::take(&mut self.known.looks) {
            assert!(looks.answer().is_some(), "a list still waits");
        }
        for i in 0..self.phones.len() {
            // The app looks after what nobody will ever tell it about when it
            // opens.
            self.restart(i);
            let phone = &self.phones[i];
            assert_eq!(phone.disk.archive.files_of_nobody(), 0, "{}", phone.user);
            assert_eq!(uploads::noted(&mut self.world, phone), [0, 0], "{}", phone.user);
            let own = self.sent.values().filter(|sent| sent.by == i);
            let places = own.filter_map(|sent| self.known.places.get(&sent.id)).flatten();
            let there = places.filter_map(|uri| self.world.server.file_at(uri));
            let shown: u64 = there.map(|(_, file)| file.len() as u64).sum();
            assert_eq!(self.world.space_of(phone), shown, "{}", phone.user);
        }
    }

    /// The files of a message went from the server with its copies.
    pub(super) fn check_places_empty(&self, message: &MessageId) {
        for uri in self.known.places.get(message).into_iter().flatten() {
            let file = self.world.server.file_at(uri);
            assert!(file.is_none(), "the server still has a file of {message}");
        }
    }
}
