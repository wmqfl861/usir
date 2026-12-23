// SPDX-License-Identifier: AGPL-3.0-only

//! Property tests: three phones start, answer, end and block chats in any
//! order while calls fail before or after the server did what they asked,
//! or hang, phones lose the network, disks are full, and apps end in the
//! middle of whatever they do.
//!
//! Along the way, no chat is active that the invited user did not accept,
//! and no request of a blocked account shows. Once everything works again:
//!
//! - every call has ended;
//! - both phones agree on every chat, and with the server on who is in its
//!   room; a request that shows on one side only is one that its receiver
//!   blocked;
//! - nothing is left to be done: no room to leave, no half of a request
//!   whose other half is there, and every chat has its key rule and its
//!   peer record.
//!
//! In the second property the server also puts its own identities and
//! devices in the place of the genuine ones: no request and no key rule goes
//! by an identity other than the one of the first chat with the account and
//! those that the user confirmed since.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::strategy::Union;
use usir_dm::engine::{ChatState, ChatView};
use usir_dm::{Engine, codes, events};
use usir_testkit::matrix::FakeMatrixClient;
use usir_types::identity::IdentityProvider;
use usir_types::matrix::{KeyRule, MatrixGateway, Membership, SyncItem};
use usir_types::{ConversationId, ErrorKind, MasterKey, Result, RoomId, UserId, UsirError};

use crate::network::{Call, Fault, Gate};
use crate::world::{Begun, Phone, World, room_of, start_with};

const PEOPLE: [&str; 3] = ["alice", "bob", "carol"];
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Something that happens. A phone is its place in [`PEOPLE`], a chat one of
/// those that the phone shows.
#[derive(Clone, Debug)]
enum Op {
    Start(usize, usize),
    Accept(usize, Index),
    Decline(usize, Index),
    Delete(usize, Index),
    CheckPeer(usize, Index),
    Block(usize, usize),
    Unblock(usize, usize),
    Sync(usize),
    SyncAll,
    Pass(Duration),
    Restart(usize),
    SetOnline(usize, bool),
    SetFull(usize, bool),
    /// The next such call goes wrong.
    Break(usize, Call, Failure),
    /// What hangs goes on.
    Release,
    /// The server shows its own identity and device for the account.
    Swap(usize),
    /// The user confirms the identity that the phone last found.
    Confirm(usize, usize),
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Down,
    AnswerLost,
    Held,
    AnswerHeld,
}

/// A phone. Most happens between the first two, so that it happens to the
/// same chats.
fn phone() -> impl Strategy<Value = usize> {
    prop_oneof![4 => Just(0), 4 => Just(1), 1 => Just(2)]
}

/// A phone and the account of another one.
fn pair() -> impl Strategy<Value = (usize, usize)> {
    (phone(), phone()).prop_map(|(a, b)| if a == b { (a, (a + 1) % PEOPLE.len()) } else { (a, b) })
}

fn op(swaps: bool) -> impl Strategy<Value = Op> {
    let call = prop::sample::select(vec![
        Call::CheckContact,
        Call::CreateRoom,
        Call::Devices,
        Call::Join,
        Call::Kick,
        Call::Leave,
        Call::SendToDevice,
        Call::WriteRecord,
    ]);
    let failure = prop::sample::select(vec![
        Failure::Down,
        Failure::AnswerLost,
        Failure::Held,
        Failure::AnswerHeld,
    ]);
    let chat = || (phone(), any::<Index>());
    let mut ops: Vec<(u32, BoxedStrategy<Op>)> = vec![
        (8, pair().prop_map(|(i, j)| Op::Start(i, j)).boxed()),
        (8, chat().prop_map(|(i, chat)| Op::Accept(i, chat)).boxed()),
        (2, chat().prop_map(|(i, chat)| Op::Decline(i, chat)).boxed()),
        (4, chat().prop_map(|(i, chat)| Op::Delete(i, chat)).boxed()),
        (1, chat().prop_map(|(i, chat)| Op::CheckPeer(i, chat)).boxed()),
        (1, pair().prop_map(|(i, j)| Op::Block(i, j)).boxed()),
        (1, pair().prop_map(|(i, j)| Op::Unblock(i, j)).boxed()),
        (8, phone().prop_map(Op::Sync).boxed()),
        (4, Just(Op::SyncAll).boxed()),
        // Not so long that a request waits for a week and is dropped.
        (
            6,
            prop_oneof![1..60u64, 60..7_200u64]
                .prop_map(|secs| Op::Pass(Duration::from_secs(secs)))
                .boxed(),
        ),
        (3, phone().prop_map(Op::Restart).boxed()),
        (
            3,
            (phone(), prop::bool::weighted(0.6))
                .prop_map(|(i, online)| Op::SetOnline(i, online))
                .boxed(),
        ),
        (
            2,
            (phone(), prop::bool::weighted(0.4))
                .prop_map(|(i, full)| Op::SetFull(i, full))
                .boxed(),
        ),
        (
            12,
            (phone(), call, failure)
                .prop_map(|(i, call, failure)| Op::Break(i, call, failure))
                .boxed(),
        ),
        (4, Just(Op::Release).boxed()),
    ];
    if swaps {
        ops.push((3, phone().prop_map(Op::Swap).boxed()));
        ops.push((3, pair().prop_map(|(i, j)| Op::Confirm(i, j)).boxed()));
    }
    Union::new_weighted(ops)
}

/// An identity and a device that the server made up for an account.
struct Impostor {
    user: UserId,
    master_key: MasterKey,
    device: Arc<FakeMatrixClient>,
}

/// The world and what the test knows about it.
struct Run {
    world: World,
    phones: Vec<Phone>,
    full: [bool; 3],
    was_full: [bool; 3],
    gates: Vec<Gate>,
    calls: Vec<Begun<Result<()>>>,
    /// Who sent the request of a chat.
    asked: BTreeMap<ConversationId, usize>,
    /// Rooms that the phone knew nothing of after a restart, because a full
    /// disk had kept it from saving anything about them.
    lost: BTreeSet<ConversationId>,
    /// The chats that the invited user accepted, whether or not the call
    /// went through.
    accepted: BTreeSet<ConversationId>,
    /// Who blocked whom at any time.
    blocked: BTreeSet<(usize, usize)>,
    /// The incoming requests that each phone has shown.
    incoming: [BTreeSet<ConversationId>; 3],
    impostors: Vec<Impostor>,
    /// By which identities a phone may take an account: that of their first
    /// chat and those the user confirmed.
    trusted: BTreeMap<(usize, UserId), BTreeSet<MasterKey>>,
}

impl Run {
    fn new() -> Self {
        let mut world = World::new();
        let phones = PEOPLE.iter().map(|name| world.phone(name)).collect();
        Self {
            world,
            phones,
            full: [false; 3],
            was_full: [false; 3],
            gates: Vec::new(),
            calls: Vec::new(),
            asked: BTreeMap::new(),
            lost: BTreeSet::new(),
            accepted: BTreeSet::new(),
            blocked: BTreeSet::new(),
            incoming: Default::default(),
            impostors: Vec::new(),
            trusted: BTreeMap::new(),
        }
    }

    fn user(&self, i: usize) -> UserId {
        self.phones[i].user.clone()
    }

    /// Begins a call of the app on phone `i`.
    fn call(&mut self, i: usize, call: impl AsyncFnOnce(Engine) -> Result<()> + 'static) {
        let engine = self.phones[i].engine();
        let begun = self.world.begin(async move { call(engine).await });
        self.calls.push(begun);
    }

    /// The chat that phone `i` shows at `index`, if it shows any.
    fn pick(&self, i: usize, index: Index) -> Option<ChatView> {
        let chats = self.phones[i].chats();
        (!chats.is_empty()).then(|| index.get(&chats).clone())
    }

    fn step(&mut self, op: Op) {
        match op {
            Op::Start(i, j) => {
                let start = start_with(&self.user(j), "Hello");
                self.call(i, async move |engine| engine.start_chat(start).await.map(drop));
            }
            Op::Accept(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    if chat.state == ChatState::Incoming {
                        self.accepted.insert(chat.id.clone());
                    }
                    self.call(i, async move |engine| engine.accept(&chat.id).await);
                }
            }
            Op::Decline(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.decline(&chat.id).await);
                }
            }
            Op::Delete(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.delete(&chat.id).await);
                }
            }
            Op::CheckPeer(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.check_peer(&chat.id).await);
                }
            }
            Op::Block(i, j) => {
                let user = self.user(j);
                self.blocked.insert((i, j));
                self.call(i, async move |engine| engine.block(user, None, true).await);
            }
            Op::Unblock(i, j) => {
                let user = self.user(j);
                self.call(i, async move |engine| engine.unblock(user).await);
            }
            // The Matrix client cannot keep what it gets either.
            Op::Sync(i) if self.full[i] => {}
            Op::Sync(i) => {
                self.world.sync(&self.phones[i]);
            }
            Op::SyncAll => self.sync_all(),
            Op::Pass(duration) => self.world.pass(duration),
            Op::Restart(i) => self.restart(i),
            Op::SetOnline(i, online) => self.world.set_online(&self.phones[i], online),
            Op::SetFull(i, full) => {
                self.full[i] = full;
                self.was_full[i] |= full;
                self.phones[i].disk.set_full(full);
            }
            Op::Break(i, call, failure) => {
                let network = &self.phones[i].network;
                match failure {
                    Failure::Down => network.fault(call, Fault::Refused(UsirError::network("down"))),
                    Failure::AnswerLost => network.fault(call, Fault::AnswerLost),
                    Failure::Held => self.gates.push(network.hold(call)),
                    Failure::AnswerHeld => self.gates.push(network.hold_answer(call)),
                }
            }
            Op::Release => self.release(),
            Op::Swap(i) => {
                let user = self.user(i);
                let device = Arc::new(self.world.server.replace_identity(&user).unwrap());
                let master_key = self.world.master_key(&user);
                self.impostors.push(Impostor {
                    user,
                    master_key,
                    device,
                });
            }
            Op::Confirm(i, j) => self.confirm(i, j),
        }
    }

    fn restart(&mut self, i: usize) {
        self.world.restart(&mut self.phones[i]);
        let phone = &self.phones[i];
        let leaving = self.world.kept(phone, "leaving/");
        for (id, _) in self.asked.iter().filter(|(_, asker)| **asker == i) {
            let room = room_of(id);
            let known = phone.view(id).is_some() || leaving.contains(&format!("leaving/{room}"));
            let [mine, _] = memberships(&mut self.world, phone, &room, None);
            if !known && mine == Some(Membership::Join) && self.lost.insert(id.clone()) {
                assert!(self.was_full[i], "the restart lost {id}");
                // The phone may know the peer no longer.
                self.trusted.retain(|(phone, _), _| *phone != i);
            }
        }
    }

    fn release(&mut self) {
        for gate in std::mem::take(&mut self.gates) {
            gate.open();
        }
        self.world.run();
    }

    fn sync_all(&mut self) {
        let phones: Vec<_> = self.phones.iter().zip(self.full).collect();
        let phones: Vec<_> = phones.into_iter().filter(|(_, full)| !full).map(|(p, _)| p).collect();
        self.world.sync_all(&phones);
    }

    fn confirm(&mut self, i: usize, j: usize) {
        let user = self.user(j);
        let (identity, of) = (self.phones[i].identity.clone(), user.clone());
        let check = self.world.call(async move { identity.last_check(&of).await.unwrap() });
        let Some(master_key) = check.and_then(|check| check.master_key) else {
            return;
        };
        if let Some(trusted) = self.trusted.get_mut(&(i, user.clone())) {
            trusted.insert(master_key);
        }
        self.world.confirm(&self.phones[i], &user);
    }

    /// What holds at any time.
    fn check(&mut self) {
        for (i, phone) in self.phones.iter().enumerate() {
            let chats = phone.chats();
            for chat in &chats {
                match chat.state {
                    ChatState::Requested => {
                        let asked = *self.asked.entry(chat.id.clone()).or_insert(i);
                        assert_eq!(asked, i, "{} asked and was asked", phone.user);
                    }
                    ChatState::Active => assert!(self.accepted.contains(&chat.id), "nobody accepted {}", chat.id),
                    ChatState::Incoming => {
                        let new = !self.incoming[i].contains(&chat.id);
                        assert!(!(new && chat.blocked), "{} asked although blocked", chat.peer);
                    }
                    ChatState::Declined | ChatState::PeerLeft => {}
                }
            }
            let incoming = chats.into_iter().filter(|chat| chat.state == ChatState::Incoming);
            self.incoming[i].extend(incoming.map(|chat| chat.id));
        }
    }

    /// What holds at any time however the server lies about identities.
    fn check_identities(&mut self) {
        for (i, phone) in self.phones.iter().enumerate() {
            for chat in phone.chats() {
                if let Some(KeyRule::Direct { peer, master_key }) = phone.network.key_rule(&room_of(&chat.id)) {
                    let first = || [master_key.clone()].into();
                    let trusted = self.trusted.entry((i, peer)).or_insert_with(first);
                    assert!(
                        trusted.contains(&master_key),
                        "the keys of {} go to an impostor",
                        chat.id
                    );
                }
            }
        }
        for impostor in &self.impostors {
            let device = impostor.device.clone();
            let items = self
                .world
                .call(async move { device.sync_once(Duration::ZERO).await.unwrap() });
            for item in items {
                let SyncItem::ToDevice(event) = item else {
                    continue;
                };
                assert_eq!(event.event_type, events::REQUEST);
                let from = self.phones.iter().position(|phone| phone.user == event.sender).unwrap();
                let trusted = &self.trusted[&(from, impostor.user.clone())];
                assert!(
                    trusted.contains(&impostor.master_key),
                    "a request of {} went to an impostor",
                    event.sender
                );
            }
        }
    }

    /// Everything works again, and the users do again what failed.
    fn heal(&mut self) {
        self.release();
        for i in 0..PEOPLE.len() {
            self.full[i] = false;
            let phone = &self.phones[i];
            phone.disk.set_full(false);
            phone.network.clear_faults();
            self.world.set_online(phone, true);
        }
        self.rest();
        for i in 0..PEOPLE.len() {
            for user in self.phones.iter().map(|phone| phone.user.clone()).collect::<Vec<_>>() {
                self.world.unblock(&self.phones[i], &user).unwrap();
            }
        }
        self.rest();
        for i in 0..PEOPLE.len() {
            for chat in self.phones[i].chats() {
                if chat.state == ChatState::Incoming && self.accepted.contains(&chat.id) {
                    self.world.accept(&self.phones[i], &chat.id).unwrap();
                }
            }
        }
        self.rest();
    }

    /// Longer than anything waits.
    fn rest(&mut self) {
        for _ in 0..2 {
            self.sync_all();
            self.world.pass(DAY + DAY / 24);
        }
        self.sync_all();
        self.check();
    }

    /// What the phones and the server have once everything worked for days.
    fn check_the_end(&mut self) {
        for call in &self.calls {
            let answer = call.answer().expect("the call ended");
            if let Err(error) = answer {
                let odd = [codes::PEER_UNAVAILABLE, codes::NOTE_UNCONFIRMED].contains(&error.code.as_str())
                    || matches!(error.kind, ErrorKind::Forbidden | ErrorKind::InvalidInput);
                assert!(!odd, "{error}");
            }
        }

        for (id, &asker) in &self.asked {
            let states: Vec<_> = self.phones.iter().map(|phone| phone.state(id)).collect();
            let of_others: Vec<_> = (0..PEOPLE.len())
                .filter(|&i| i != asker && states[i].is_some())
                .collect();
            assert!(of_others.len() < 2, "{id} shows for all three: {states:?}");
            let other = of_others.first().and_then(|&i| states[i]);
            match (states[asker], other) {
                (None, None)
                | (Some(ChatState::Requested), Some(ChatState::Incoming))
                | (Some(ChatState::Active), Some(ChatState::Active))
                | (Some(ChatState::Declined | ChatState::PeerLeft), None)
                | (None, Some(ChatState::PeerLeft)) => {}
                (Some(ChatState::Requested), None) => {
                    let peer = self.phones[asker].view(id).unwrap().peer;
                    let peer = self.phones.iter().position(|phone| phone.user == peer).unwrap();
                    assert!(self.blocked.contains(&(peer, asker)), "the request {id} got lost");
                }
                other => panic!("{id}: {other:?}"),
            }
        }

        for i in 0..PEOPLE.len() {
            let chats = self.phones[i].chats();
            for chat in &chats {
                self.check_chat(i, chat);
            }
            for id in self.asked.keys() {
                if !chats.iter().any(|chat| chat.id == *id) && !self.lost.contains(id) {
                    let [mine, _] = memberships(&mut self.world, &self.phones[i], &room_of(id), None);
                    assert_ne!(mine, Some(Membership::Join), "{id} is gone but not left");
                }
            }
            for key in self.world.kept(&self.phones[i], "") {
                // No request comes for a room that the requester's phone
                // did not keep.
                let (kind, rest) = key.split_once('/').unwrap();
                let room = rest.split_once("/@").map_or(rest, |(room, _)| room);
                let id = ConversationId::new(format!("dm/{room}"));
                let expected = match kind {
                    "invite" => !self.asked.contains_key(&id) || self.lost.contains(&id),
                    // A copy that came once the request was answered or
                    // withdrawn, or the invitation came while its sender was
                    // blocked.
                    "request" => {
                        let asker = self.asked[&id];
                        self.phones[asker].state(&id) != Some(ChatState::Requested)
                            || self.blocked.contains(&(i, asker))
                    }
                    "known" => true,
                    _ => false,
                };
                assert!(expected, "{} still has {key}", self.phones[i].user);
            }
        }
    }

    /// The chat has what belongs to its state.
    fn check_chat(&mut self, i: usize, chat: &ChatView) {
        let phone = &self.phones[i];
        assert_eq!(chat.alerts, [], "{}", chat.id);
        let (invite, join, leave) = (Membership::Invite, Membership::Join, Membership::Leave);
        let members = memberships(&mut self.world, phone, &room_of(&chat.id), Some(&chat.peer));
        let expected: &[_] = match chat.state {
            ChatState::Requested => &[[join, invite]],
            ChatState::Incoming => &[[invite, join]],
            ChatState::Active => &[[join, join]],
            ChatState::Declined => &[[join, leave]],
            // The other one is taken out by a requester who withdraws while
            // this account accepts.
            ChatState::PeerLeft => &[[join, leave], [leave, join], [leave, leave]],
        };
        assert!(
            expected.iter().any(|e| members == e.map(Some)),
            "{}: {:?}, but the room has {members:?}",
            chat.id,
            chat.state
        );
        if matches!(chat.state, ChatState::Requested | ChatState::Active) {
            let master_key = self.world.master_key(&chat.peer);
            let record = self.world.peer_record(phone, &chat.id).expect("a peer record");
            assert_eq!(record["peer"], chat.peer.as_str());
            assert_eq!(record["peer_master_key"], master_key.as_str());
            let rule = KeyRule::Direct {
                peer: chat.peer.clone(),
                master_key,
            };
            assert_eq!(phone.network.key_rule(&room_of(&chat.id)), Some(rule));
        }
    }
}

/// The memberships of the account of `phone` and of `peer` in `room`, as far
/// as the phone knows.
fn memberships(world: &mut World, phone: &Phone, room: &RoomId, peer: Option<&UserId>) -> [Option<Membership>; 2] {
    let (client, room) = (phone.client(), room.clone());
    let members = world.call(async move { client.members(&room).await.unwrap_or_default() });
    let of = |user: &UserId| members.iter().find(|m| m.user_id == *user).map(|m| m.membership);
    [of(&phone.user), peer.and_then(of)]
}

/// 128 cases per property in CI; `PROPTEST_CASES` asks for more.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok());
    ProptestConfig {
        cases: cases.unwrap_or(128),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn the_phones_agree_once_everything_works_again(ops in prop::collection::vec(op(false), 1..60)) {
        let mut run = Run::new();
        for op in ops {
            run.step(op);
            run.check();
        }
        run.heal();
        run.check_the_end();
    }

    #[test]
    fn nothing_goes_to_an_identity_that_the_user_did_not_confirm(ops in prop::collection::vec(op(true), 1..60)) {
        let mut run = Run::new();
        for op in ops {
            run.step(op);
            run.check();
            run.check_identities();
        }
    }
}
