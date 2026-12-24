// SPDX-License-Identifier: AGPL-3.0-only

//! An account moves to another phone face to face, as [`OldPhone`] sends it
//! and [`NewPhone`] takes it; and what either does when it is not the
//! account's other phone that is at the other end.

use std::collections::HashSet;

use futures::stream::{BoxStream, StreamExt as _};
use tokio::sync::{Semaphore, watch};
use usir_testkit::transport::{FakeLocalNetwork, LoopbackLink};
use usir_types::ConversationId;
use usir_types::archive::{ArchiveRow, ConversationKind, FileRole, ImportSource, ModuleImport, ModuleImported};
use usir_types::transport::{LocalChannel, LocalConnector, LocalInvite, LocalListening, codes as transport_codes};
use zeroize::Zeroizing;

use super::files::{COUNTED, FILES, SPARE, bytes, contents, fill_with_files, known, memory, owner, put};
use super::moving::{
    ALL, Chats, Old, backup_of, conversation, fill, is_of_contacts, lock, message, next_phone, old_phone, private_keys,
    record, restored, room_keys, rows, send,
};
use super::*;
use crate::backup::body::{BackupReader, BackupWriter, Entry};
use crate::backup::codes as backup_codes;
use crate::backup::files::{FileName, OwnFiles, PIECE_BYTES, Unproven};
use crate::backup::import::Imported;
use crate::links::{Link, MigrationCode, Site};
use crate::migration::frame::{Frame, MAX_DATA_BYTES, MAX_NAMES, StopReason};
use crate::migration::hello::{Hello, Role};
use crate::migration::{Migration, NewPhone, OldPhone, Rest, Stage, State, codes as migration_codes, digits};

type TestSetup<'a> = Setup<'a, RealIdentityHarness>;
type Outcome = Result<Imported, (ErrorKind, String)>;

/// Everything else on a phone. It notes what it is told.
#[derive(Default)]
struct Others {
    told: Mutex<Vec<&'static str>>,
    does_not_stop: bool,
    /// It takes until the test says so to stop.
    is_slow: watch::Sender<bool>,
    /// Why the phone cannot go on, once that is so.
    over: watch::Sender<Option<UsirError>>,
}

impl Others {
    fn told(&self) -> Vec<&'static str> {
        lock(&self.told).clone()
    }

    /// Waits until it is told to stop.
    async fn is_told(&self) {
        while self.told().is_empty() {
            tokio::task::yield_now().await;
        }
    }

    /// The phone cannot go on from now on.
    fn end(&self) {
        self.over.send_replace(Some(UsirError::closed("the login is over")));
    }
}

#[async_trait]
impl Rest for Others {
    async fn stop(&self) -> Result<()> {
        lock(&self.told).push("stop");
        let mut is_slow = self.is_slow.subscribe();
        is_slow.wait_for(|is_slow| !is_slow).await.unwrap();
        if self.does_not_stop {
            return Err(UsirError::internal("it does not stop"));
        }
        Ok(())
    }

    async fn go_on(&self) {
        lock(&self.told).push("go on");
    }

    async fn over(&self) -> UsirError {
        let mut over = self.over.subscribe();
        let why = over.wait_for(Option::is_some).await.unwrap().clone();
        why.unwrap()
    }
}

/// The direct chats of a new phone that takes in nothing of them until the
/// test lets it: it stands still in the middle of everything.
struct Held {
    chats: Arc<Chats>,
    reached: Semaphore,
    free: Semaphore,
}

impl Held {
    async fn is_reached(&self) {
        self.reached.acquire().await.unwrap().forget();
    }

    fn let_go(&self) {
        self.free.add_permits(Semaphore::MAX_PERMITS / 2);
    }
}

#[async_trait]
impl ModuleImport for Held {
    async fn import(&self, rows: Vec<ArchiveRow>, from: ImportSource) -> Result<ModuleImported> {
        self.reached.add_permits(1);
        self.free.acquire().await.unwrap().forget();
        self.chats.import(rows, from).await
    }
}

/// Both phones of an account, on one local network.
struct Nearby {
    network: FakeLocalNetwork,
    clock: Arc<ManualClock>,
    old: Arc<DeviceIdentity>,
    new: Arc<DeviceIdentity>,
    /// The rest of the old phone, and of the new one.
    others: Arc<Others>,
    others_on_new: Arc<Others>,
}

impl Nearby {
    fn new(harness: &RealIdentityHarness, old: &DeviceIdentity, new: Arc<DeviceIdentity>) -> Self {
        let clock = harness.clock.clone();
        Self {
            network: FakeLocalNetwork::new(clock.clone(), Arc::new(SeededRng::new(77))),
            clock,
            old: Arc::new(restarted(old)),
            new,
            others: Arc::default(),
            others_on_new: Arc::default(),
        }
    }

    /// The new phone waits for the old one.
    fn receive(&self) -> Shown {
        self.receive_into(Chats::new(&self.new.archive))
    }

    fn receive_into(&self, direct_chats: Arc<dyn ModuleImport>) -> Shown {
        let new_phone = NewPhone {
            connector: Arc::new(self.network.connector()),
            identity: self.new.clone(),
            direct_chats,
            rest: self.others_on_new.clone(),
            site: Site::OFFICIAL,
        };
        assert_eq!(format!("{new_phone:?}"), "NewPhone");
        Shown::of(new_phone.receive())
    }

    /// The old phone has scanned `code`.
    fn send(&self, code: MigrationCode) -> Shown {
        let old_phone = OldPhone {
            connector: Arc::new(self.network.connector()),
            identity: self.old.clone(),
            rest: self.others.clone(),
        };
        assert_eq!(format!("{old_phone:?}"), "OldPhone");
        Shown::of(old_phone.send(code))
    }

    /// Both, up to where the new phone stands still in the middle.
    async fn halfway(&self) -> (Shown, Shown, Arc<Held>) {
        let held = Arc::new(Held {
            chats: Chats::new(&self.new.archive),
            reached: Semaphore::new(0),
            free: Semaphore::new(0),
        });
        let mut new = self.receive_into(held.clone());
        let old = self.send(new.code().await);
        held.is_reached().await;
        (old, new, held)
    }

    /// Waits until the old phone, which the user stops while the new one
    /// stands still, has noticed: it gives that one two seconds to hear it.
    async fn old_phone_stops(&self) {
        let limit = self.clock.now().saturating_add(Duration::from_secs(2));
        while self.clock.next_deadline() != Some(limit) {
            tokio::task::yield_now().await;
        }
    }

    /// Somebody else connects with `code`.
    async fn stranger(&self, code: &MigrationCode) -> Stranger {
        let (phone, invite) = code.to_invite();
        let channel = self.network.connector().dial(phone, &invite).await.unwrap();
        Stranger { channel }
    }

    /// The old phone has scanned the code of somebody who says that this is
    /// `device`.
    async fn send_to(&self, device: &DeviceTarget) -> (Shown, Stranger) {
        let listening = self.network.connector().listen(device.clone()).await.unwrap();
        let code = MigrationCode::of_invite(device, &listening.invite()).unwrap();
        let old = self.send(code);
        let channel = listening.accepted().await.unwrap();
        (old, Stranger { channel })
    }

    /// Moves the clock on by `seconds` once `count` wait for it.
    async fn pass(&self, count: usize, seconds: u64) {
        while self.clock.pending_sleeps() < count {
            tokio::task::yield_now().await;
        }
        self.clock.advance(Duration::from_secs(seconds));
    }
}

/// A migration, and everything that its page has shown.
struct Shown {
    migration: Migration,
    states: BoxStream<'static, State>,
    seen: Vec<State>,
}

impl Shown {
    fn of(migration: Migration) -> Self {
        let states = migration.states();
        Self {
            migration,
            states,
            seen: Vec::new(),
        }
    }

    /// The next state that `pick` takes.
    async fn until<T>(&mut self, pick: impl Fn(&State) -> Option<T>) -> T {
        loop {
            let Some(state) = self.states.next().await else {
                panic!("it ended after {:?}", self.seen);
            };
            self.seen.push(state);
            if let Some(picked) = self.seen.last().and_then(&pick) {
                return picked;
            }
        }
    }

    /// The next QR code of the new phone.
    async fn code(&mut self) -> MigrationCode {
        let link = |state: &State| match state {
            State::ShowCode { link, device_id, .. } => Some((link.clone(), device_id.clone())),
            _ => None,
        };
        let (link, device_id) = self.until(link).await;
        let Ok(Link::Migration(code)) = Site::OFFICIAL.parse(&link) else {
            panic!("not a QR code for moving");
        };
        assert_eq!(code.device_id(), device_id.as_str());
        code
    }

    /// The digits on the old phone.
    async fn digits(&mut self) -> String {
        self.until(|state| match state {
            State::ShowDigits { digits } => Some(digits.clone()),
            _ => None,
        })
        .await
    }

    /// Waits until the new phone asks for the digits.
    async fn asks(&mut self) {
        self.until(|state| (*state == State::EnterDigits).then_some(())).await;
    }

    /// How it ends.
    async fn end(&mut self) -> Outcome {
        let outcome = self
            .until(|state| match state {
                State::Done { imported } => Some(Ok(*imported)),
                State::Failed { error } => Some(Err(code(error.clone()))),
                _ => None,
            })
            .await;
        assert_eq!(self.states.next().await, None, "nothing comes after the end");
        assert_eq!(
            self.migration.states().collect::<Vec<_>>().await,
            self.seen[self.seen.len() - 1..]
        );
        outcome
    }

    /// What it showed of how far it was: the bytes that were there, of how
    /// many, and with what.
    fn progress(&self) -> Vec<(u64, Option<u64>, Stage)> {
        let shown = self.seen.iter().filter_map(|state| match state {
            State::Transferring { done, total, stage } => Some((*done, *total, *stage)),
            _ => None,
        });
        shown.collect()
    }

    /// Whether the user had anything to do with digits.
    fn had_digits(&self) -> bool {
        let digits = |state: &State| matches!(state, State::ShowDigits { .. } | State::EnterDigits);
        self.seen.iter().any(digits)
    }
}

/// Somebody who sends what the test wants.
struct Stranger {
    channel: LocalChannel,
}

impl Stranger {
    async fn say(&self, frame: Frame) {
        self.say_bytes(frame.encode().unwrap()).await;
    }

    async fn say_bytes(&self, frame: Vec<u8>) {
        self.channel.transport.send(frame).await.unwrap();
    }

    /// The next frame that says something, or `None` once it is over.
    async fn hears(&self) -> Option<Frame> {
        loop {
            match Frame::decode(self.channel.transport.recv().await.unwrap()?) {
                Some(Frame::Alive) => {}
                frame => return Some(frame.expect("a frame that can be read")),
            }
        }
    }

    async fn hears_hello(&self) -> String {
        match self.hears().await {
            Some(Frame::Hello(hello)) => hello,
            other => panic!("not a hello: {other:?}"),
        }
    }

    /// Everything until it is over.
    async fn hears_all(&self) -> Vec<Frame> {
        let mut heard = Vec::new();
        while let Some(frame) = self.hears().await {
            if matches!(frame, Frame::Stop(_)) {
                self.channel.transport.close().await;
            }
            heard.push(frame);
        }
        heard
    }
}

fn failed(kind: ErrorKind, code: &str) -> Outcome {
    Err((kind, code.to_owned()))
}

fn stopped() -> Outcome {
    failed(ErrorKind::Cancelled, client_codes::CANCELLED)
}

fn interrupted() -> Outcome {
    failed(ErrorKind::Network, migration_codes::INTERRUPTED)
}

/// This phone cannot go on.
fn closed() -> Outcome {
    Err(code(UsirError::closed("the login is over")))
}

fn refused() -> Outcome {
    failed(ErrorKind::Conflict, migration_codes::REFUSED)
}

fn other_phone() -> Outcome {
    failed(ErrorKind::Conflict, migration_codes::OTHER_PHONE)
}

fn not_nearby() -> Outcome {
    failed(ErrorKind::Network, migration_codes::NOT_NEARBY)
}

/// The two phones of a key identity: the new one is logged in with the seed.
async fn of_key_identity(harness: &RealIdentityHarness, setup: &TestSetup<'_>, seed: u64) -> Nearby {
    let (alice, _) = old_phone(setup, seed).await;
    let new = restored(setup, &backup_of(&alice).await, seed + 10).await;
    Nearby::new(harness, &alice.identity, new)
}

/// The two phones of an account that is none: the new one is logged in as
/// usual.
async fn of_regular_account(harness: &RealIdentityHarness, setup: &TestSetup<'_>, seed: u64) -> Nearby {
    let alice = regular_with_everything(setup, "alice", seed).await;
    let new = next_phone(setup, &alice.user_id(), seed + 10).await;
    Nearby::new(harness, &alice.identity, new)
}

async fn regular_with_everything<'a>(setup: &TestSetup<'a>, name: &str, seed: u64) -> Old<'a> {
    let alice = setup.regular_account(name, seed).await;
    let recovery = passphrase("correct horse battery staple");
    alice.client.enable_recovery(&recovery).await.unwrap();
    alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
    fill(&*alice.identity.archive).await;
    send(&alice).await;
    alice
}

/// Whether the new phone has what the old one has.
async fn is_all_there(nearby: &Nearby) {
    let (old, new) = (&*nearby.old, &*nearby.new);
    let of_modules = |mut rows: Vec<ArchiveRow>| {
        rows.retain(|row| !is_of_contacts(row));
        rows
    };
    let there = of_modules(rows(&*new.archive).await);
    assert_eq!(there, of_modules(rows(&*old.archive).await));
    assert_eq!(private_keys(new).await, private_keys(old).await);
    assert_eq!(room_keys(new).await, room_keys(old).await);
    assert_eq!(sealed_with(new).await, sealed_with(old).await);
}

/// What the conversations of [`fill`] are.
fn kind_of(conversation: &ConversationId) -> ConversationKind {
    match conversation.as_str() {
        "c-chat" => ConversationKind::Direct,
        _ => ConversationKind::Channel,
    }
}

/// A backup of the account with its key and nothing else.
async fn backup_of_nothing(nearby: &Nearby) -> Vec<u8> {
    let user_id = nearby.old.this_device().unwrap().user_id;
    let front = nearby.old.backup_front(&user_id).await.unwrap();
    BackupWriter::to_body(&front).finish().to_vec()
}

/// Whether the new phone has nothing of it.
async fn is_nothing_there(nearby: &Nearby) {
    assert_eq!(rows(&*nearby.new.archive).await, []);
    assert_eq!(room_keys(&nearby.new).await, Vec::<Json>::new());
    assert_eq!(private_keys(&nearby.new).await.cross_signing, None);
}

/// Both phones make their keys from the same seed, and so they know each
/// other without the user.
#[test]
fn a_key_identity_moves_from_phone_to_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 700).await;
        let chats = Chats::new(&nearby.new.archive);
        let mut new = nearby.receive_into(chats.clone());
        let mut old = nearby.send(new.code().await);
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
        assert!(!old.had_digits() && !new.had_digits());
        // One that shows a QR code after that says that something went wrong.
        assert!(matches!(new.seen[0], State::ShowCode { .. }), "{:?}", new.seen);
        is_all_there(&nearby).await;
        assert_eq!(chats.source(), Some(ImportSource::OldPhone));
        // The new phone goes on from here.
        assert_eq!(nearby.others.told(), ["stop"]);
        assert_eq!(nearby.others_on_new.told(), ["stop", "go on"]);
        assert!(!nearby.network.links()[0].is_open());
    });
}

/// The server tells the phones which device has which key, and it could tell
/// the new phone anything: so the user types the digits.
#[test]
fn a_regular_account_moves_after_the_digits() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 720).await;
        let mut new = nearby.receive();
        let early = new.migration.enter_digits("123456").unwrap_err();
        assert_eq!(early.kind, ErrorKind::InvalidInput);
        let mut old = nearby.send(new.code().await);
        let digits = old.digits().await;
        new.asks().await;
        is_nothing_there(&nearby).await;
        // What is no try, two wrong ones, and the right ones.
        let enter = |typed: &str| new.migration.enter_digits(typed);
        for _ in 0..5 {
            assert_eq!(enter("12 345").unwrap_err().kind, ErrorKind::InvalidInput);
        }
        let wrong = if digits == "000000" { "000001" } else { "000000" };
        assert!(!enter(wrong).unwrap() && !enter(wrong).unwrap());
        assert!(nearby.others.told().is_empty());
        let (first, last) = digits.split_at(3);
        assert!(enter(&format!(" {first} {last} ")).unwrap());
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
        assert_eq!(
            new.migration.enter_digits(&digits).unwrap_err().kind,
            ErrorKind::InvalidInput
        );
        is_all_there(&nearby).await;
        assert_eq!(nearby.others.told(), ["stop"]);
    });
}

/// An old phone that the user logged in on without the recovery key has none
/// of the account's private keys. It has the messages all the same.
#[test]
fn an_old_phone_without_the_private_keys_hands_over_the_rest() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = regular_with_everything(&setup, "alice", 730).await.user_id();
        let old = next_phone(&setup, &alice, 731).await;
        fill(&*old.archive).await;
        let nearby = Nearby::new(&harness, &old, next_phone(&setup, &alice, 732).await);
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let digits = old.digits().await;
        new.asks().await;
        assert!(new.migration.enter_digits(&digits).unwrap());
        let all = Imported { room_keys: 0, ..ALL };
        assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
        assert_eq!(rows(&*nearby.new.archive).await, rows(&*nearby.old.archive).await);
        assert_eq!(private_keys(&nearby.new).await.cross_signing, None);
    });
}

#[test]
fn three_times_wrong_digits_end_it() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 740).await;
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let digits = old.digits().await;
        new.asks().await;
        let wrong = if digits == "000000" { "000001" } else { "000000" };
        for _ in 0..3 {
            assert!(!new.migration.enter_digits(wrong).unwrap());
        }
        assert!(new.migration.enter_digits(&digits).is_err());
        assert_eq!((old.end().await, new.end().await), (refused(), refused()));
        is_nothing_there(&nearby).await;
        assert!(nearby.others.told().is_empty() && nearby.others_on_new.told().is_empty());
    });
}

/// What somebody says first who is not the account's old phone.
#[derive(Clone, Copy, Debug)]
enum Says {
    /// Goes away again.
    Nothing,
    /// Stays, and says nothing.
    Silence,
    /// What is no frame.
    Rubbish,
    /// A frame that is not the first one.
    AnotherFrame,
    /// What the new phone said.
    TheSame,
    /// That it is the old phone, signed with another key.
    AnotherKey,
    /// What the old phone says on another channel.
    AnotherChannel,
}

impl Says {
    const ALL: [Self; 7] = [
        Self::Nothing,
        Self::Silence,
        Self::Rubbish,
        Self::AnotherFrame,
        Self::TheSame,
        Self::AnotherKey,
        Self::AnotherChannel,
    ];

    /// Says it as the `role` that the phone of `nearby` at the other end
    /// waits for.
    async fn to(self, stranger: &Stranger, nearby: &Nearby, role: Role) {
        let heard = stranger.hears_hello().await;
        let real = if role == Role::Old { &nearby.old } else { &nearby.new };
        let commit = (role == Role::Old && real.needs_digits().unwrap()).then_some([7; 32]);
        let handshake = stranger.channel.handshake_hash;
        let hello = match self {
            Self::Nothing => return stranger.channel.transport.close().await,
            // The time that the new phone gives, its silence and its own
            // word that it is there.
            Self::Silence => return nearby.pass(3, 10).await,
            Self::Rubbish => return stranger.say_bytes(b"GET / HTTP/1.1".to_vec()).await,
            Self::AnotherFrame => return stranger.say(Frame::Ready).await,
            Self::TheSame => heard,
            Self::AnotherKey => {
                let this = real.this_device().unwrap();
                let mut object = Hello {
                    role,
                    user_id: this.user_id,
                    handshake,
                    device_id: real.needs_digits().unwrap().then_some(this.device_id),
                    commit,
                }
                .to_object();
                let stranger = IdentitySeed::generate(&SeededRng::new(4711)).identity_key();
                stranger.sign(&mut object).unwrap();
                Value::Object(object).to_canonical().unwrap()
            }
            Self::AnotherChannel => real.sign_hello(role, &[9; 32], commit).await.unwrap(),
        };
        stranger.say(Frame::Hello(hello)).await;
    }
}

/// Whoever photographs the QR code is faster than the old phone. The new
/// phone notices each, and shows another QR code twice.
#[test]
fn somebody_else_who_used_the_code_is_not_the_old_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let key_identity = of_key_identity(&harness, &setup, 760).await;
        let regular = of_regular_account(&harness, &setup, 780).await;
        for nearby in [key_identity, regular] {
            for says in Says::ALL {
                let mut new = nearby.receive();
                let mut spoiled = Vec::new();
                for _ in 0..3 {
                    let code = new.code().await;
                    assert!(!spoiled.contains(&code), "every code is another one");
                    let stranger = nearby.stranger(&code).await;
                    says.to(&stranger, &nearby, Role::Old).await;
                    let heard = stranger.hears_all().await;
                    let not_own = [Frame::Stop(StopReason::NotOwn)];
                    let failed = [Frame::Stop(StopReason::Failed)];
                    let expected: &[Frame] = match says {
                        Says::Nothing | Says::Silence => &[],
                        Says::Rubbish | Says::AnotherFrame => &failed,
                        Says::TheSame | Says::AnotherKey | Says::AnotherChannel => &not_own,
                    };
                    assert_eq!(heard, expected, "{says:?}");
                    spoiled.push(code);
                }
                assert_eq!(new.end().await, refused(), "{says:?}");
                assert!(!new.had_digits());
            }
            is_nothing_there(&nearby).await;

            // Two of them, and then the old phone.
            let mut new = nearby.receive();
            for says in [Says::TheSame, Says::Nothing] {
                let stranger = nearby.stranger(&new.code().await).await;
                says.to(&stranger, &nearby, Role::Old).await;
                stranger.hears_all().await;
            }
            let mut old = nearby.send(new.code().await);
            if nearby.new.needs_digits().unwrap() {
                let digits = old.digits().await;
                new.asks().await;
                assert!(new.migration.enter_digits(&digits).unwrap());
            }
            assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
            is_all_there(&nearby).await;
        }
    });
}

/// The user scans the QR code of a phone that is not the account's new one,
/// whatever that says it is.
#[test]
fn the_old_phone_gives_nothing_to_another_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let key_identity = of_key_identity(&harness, &setup, 800).await;
        let regular = of_regular_account(&harness, &setup, 820).await;
        for nearby in [key_identity, regular] {
            for says in Says::ALL {
                let (mut old, stranger) = nearby.send_to(&nearby.new.this_device().unwrap()).await;
                says.to(&stranger, &nearby, Role::New).await;
                let heard = stranger.hears_all().await;
                let (expected, end) = match says {
                    Says::Nothing | Says::Silence => (None, interrupted()),
                    Says::Rubbish | Says::AnotherFrame => (Some(StopReason::Failed), interrupted()),
                    Says::TheSame | Says::AnotherKey | Says::AnotherChannel => {
                        (Some(StopReason::NotOwn), other_phone())
                    }
                };
                let expected: Vec<_> = expected.into_iter().map(Frame::Stop).collect();
                assert_eq!(heard, expected, "{says:?}");
                assert_eq!(old.end().await, end, "{says:?}");
                // Its page shows that from the start, and nothing after it.
                assert_eq!(old.seen[..old.seen.len() - 1], [State::Connecting], "{says:?}");
            }

            // The code itself says that it is another account, and nobody
            // hears of this phone.
            let links = nearby.network.links().len();
            let other = DeviceTarget {
                user_id: UserId::new("@ubobaaaaaaaaaaaaaa:hs1.usir.test"),
                ..nearby.new.this_device().unwrap()
            };
            let listening = nearby.network.connector().listen(other.clone()).await.unwrap();
            let code = MigrationCode::of_invite(&other, &listening.invite()).unwrap();
            assert_eq!(nearby.send(code).end().await, other_phone());
            assert_eq!(nearby.network.links().len(), links);
            assert!(nearby.others.told().is_empty());
        }
    });
}

/// A device that is not the one in the QR code, that the server does not
/// know, or that is the new phone itself, though it signs with the key that
/// it has.
#[test]
fn a_regular_account_knows_its_devices_from_the_server() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 840).await;
        let user = nearby.old.this_device().unwrap().user_id;
        let third = next_phone(&setup, &user, 851).await;
        let bob = setup.regular_account("bob", 852).await;
        let gone = DeviceTarget {
            user_id: user.clone(),
            ..device(&bob.client)
        };
        // Signed by the third phone, and by the phone of somebody else.
        for (named, signs) in [(nearby.new.this_device().unwrap(), &*third), (gone, &bob.identity)] {
            let (mut old, stranger) = nearby.send_to(&named).await;
            let mut object = Hello {
                role: Role::New,
                user_id: user.clone(),
                handshake: stranger.channel.handshake_hash,
                device_id: Some(named.device_id),
                commit: None,
            }
            .to_object();
            let message = String::from_utf8(signing::signing_input(&object).unwrap()).unwrap();
            let signature = signs.crypto.sign_with_device_key(&message).await.unwrap();
            object.insert(signing::SIG.to_owned(), b64::encode(&signature).into());
            let hello = Value::Object(object).to_canonical().unwrap();
            stranger.say(Frame::Hello(hello)).await;
            stranger.hears_hello().await;
            assert_eq!(stranger.hears_all().await, [Frame::Stop(StopReason::NotOwn)]);
            assert_eq!(old.end().await, other_phone());
        }
        assert!(nearby.others.told().is_empty());

        let mut new = nearby.receive();
        let stranger = nearby.stranger(&new.code().await).await;
        let handshake = stranger.channel.handshake_hash;
        let itself = nearby.new.sign_hello(Role::Old, &handshake, Some([7; 32])).await;
        stranger.say(Frame::Hello(itself.unwrap())).await;
        stranger.hears_hello().await;
        assert_eq!(stranger.hears_all().await, [Frame::Stop(StopReason::NotOwn)]);
    });
}

/// Whoever is at the other end with a device of the account, which the
/// server can make up, still does not know what the user types.
#[test]
fn a_device_of_the_account_is_not_enough() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 860).await;
        let user = nearby.new.this_device().unwrap().user_id;
        let made_up = next_phone(&setup, &user, 871).await;
        let connects = async |new: &mut Shown| {
            let stranger = nearby.stranger(&new.code().await).await;
            stranger.hears_hello().await;
            let handshake = stranger.channel.handshake_hash;
            let commit = digits::commitment(&handshake, &[1; 32]);
            let hello = made_up.sign_hello(Role::Old, &handshake, Some(commit)).await.unwrap();
            stranger.say(Frame::Hello(hello)).await;
            let Some(Frame::Nonce(of_new)) = stranger.hears().await else {
                panic!("the number of the new phone");
            };
            (stranger, of_new)
        };

        // It would like another number, now that it knows the other one.
        let mut new = nearby.receive();
        let (stranger, _) = connects(&mut new).await;
        stranger.say(Frame::Nonce([2; 32])).await;
        assert_eq!(stranger.hears_all().await, [Frame::Stop(StopReason::NotOwn)]);
        assert_eq!(new.end().await, refused());
        assert!(!new.had_digits());

        // The user types what the old phone shows, or nothing.
        let mut new = nearby.receive();
        let (stranger, of_new) = connects(&mut new).await;
        stranger.say(Frame::Nonce([1; 32])).await;
        new.asks().await;
        let shown = digits::digits(&stranger.channel.handshake_hash, &[1; 32], &of_new);
        let wrong = if shown == "000000" { "000001" } else { "000000" };
        for _ in 0..3 {
            assert!(!new.migration.enter_digits(wrong).unwrap());
        }
        assert_eq!(stranger.hears_all().await, [Frame::Stop(StopReason::WrongDigits)]);
        assert_eq!(new.end().await, refused());

        // Only the user can say that it is the old phone.
        let mut new = nearby.receive();
        let (stranger, _) = connects(&mut new).await;
        stranger.say(Frame::Nonce([1; 32])).await;
        new.asks().await;
        stranger.say(Frame::Start { about_bytes: 1 }).await;
        assert_eq!(stranger.hears_all().await, [Frame::Stop(StopReason::Failed)]);
        assert_eq!(new.end().await, interrupted());
        is_nothing_there(&nearby).await;
    });
}

/// Each phone hears from the other one why that ends it.
#[test]
fn the_reason_of_the_other_phone_gets_through() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1090).await;
        for (reason, on_the_old_phone, on_the_new_phone) in [
            (StopReason::Cancelled, stopped(), stopped()),
            (StopReason::NotOwn, other_phone(), refused()),
            (StopReason::WrongDigits, refused(), refused()),
            (StopReason::Failed, interrupted(), interrupted()),
        ] {
            let mut new = nearby.receive();
            let as_old = nearby.stranger(&new.code().await).await;
            let (mut old, as_new) = nearby.send_to(&nearby.new.this_device().unwrap()).await;
            for (stranger, real, role) in [(as_old, &nearby.old, Role::Old), (as_new, &nearby.new, Role::New)] {
                let handshake = stranger.channel.handshake_hash;
                let hello = real.sign_hello(role, &handshake, None).await.unwrap();
                stranger.hears_hello().await;
                stranger.say(Frame::Hello(hello)).await;
                if role == Role::Old {
                    assert_eq!(stranger.hears().await, Some(Frame::Ready));
                }
                stranger.say(Frame::Stop(reason)).await;
            }
            assert_eq!(old.end().await, on_the_old_phone, "{reason:?}");
            assert_eq!(new.end().await, on_the_new_phone, "{reason:?}");
        }
        is_nothing_there(&nearby).await;
        assert!(nearby.others.told().is_empty());
    });
}

/// A phone that is logged in to another account than its key identity's has
/// nothing to sign with.
#[test]
fn a_key_identity_does_not_speak_for_another_account() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let bob = setup.key_account(1100).await;
        let phone = setup.phone(1101);
        let own = phone.identity.create_key_identity(SERVER, MnemonicLanguage::English);
        own.await.unwrap();
        phone.log_in(&setup.server, &bob.user_id()).await;
        for role in [Role::Old, Role::New] {
            let error = phone.identity.sign_hello(role, &[9; 32], None).await.unwrap_err();
            assert_eq!(code(error), (ErrorKind::Conflict, codes::OTHER_ACCOUNT.into()));
        }
    });
}

/// The old phone is bound to its number from the start, and tells it only
/// when it has the other one: nobody can choose a number for which the digits
/// come out right.
#[test]
fn the_old_phone_tells_its_number_last() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    // On one thread the phone gets its turn whenever the test waits.
    let runtime = tokio::runtime::Builder::new_current_thread().build();
    runtime.unwrap().block_on(async {
        let nearby = of_regular_account(&harness, &setup, 870).await;
        let (mut old, stranger) = nearby.send_to(&nearby.new.this_device().unwrap()).await;
        let handshake = stranger.channel.handshake_hash;
        let hello: Json = serde_json::from_str(&stranger.hears_hello().await).unwrap();
        let of_new = nearby.new.sign_hello(Role::New, &handshake, None).await.unwrap();
        harness.network.slow_down("own_device_signing_key");
        stranger.say(Frame::Hello(of_new)).await;
        harness.network.slow_request().await;
        // Now that it knows the other one, it waits: for the number, for any
        // sign of life, and to give one itself.
        while nearby.clock.pending_sleeps() < 3 {
            tokio::task::yield_now().await;
        }
        for _ in 0..1000 {
            tokio::task::yield_now().await;
        }
        let link = nearby.network.links()[0].clone();
        assert_eq!(link.stats(0).sent + link.stats(1).sent, 2, "a hello of each");
        stranger.say(Frame::Nonce([1; 32])).await;
        let Some(Frame::Nonce(of_old)) = stranger.hears().await else {
            panic!("the number of the old phone");
        };
        assert_eq!(hello["commit"], b64::encode(&digits::commitment(&handshake, &of_old)));
        assert_eq!(old.digits().await, digits::digits(&handshake, &of_old, &[1; 32]));
    });
}

/// A phone that is known sends what no old phone of the account would.
#[test]
fn only_a_backup_of_the_account_is_taken() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        // One backup is from before the key was replaced.
        let (alice, _) = old_phone(&setup, 880).await;
        let earlier = backup_of(&alice).await;
        setup.rotate(&alice).await;
        let new = restored(&setup, &backup_of(&alice).await, 890).await;
        let key_identity = Nearby::new(&harness, &alice.identity, new);
        let regular = of_regular_account(&harness, &setup, 900).await;
        let bob = regular_with_everything(&setup, "bob", 920).await;
        let of_bob = backup_of(&bob).await;
        let (carol, _) = old_phone(&setup, 930).await;
        let of_carol = backup_of(&carol).await;
        for nearby in [key_identity, regular] {
            let start = || Frame::Start { about_bytes: 0 };
            let end = || Frame::End {
                left_out: 0,
                skipped: 0,
            };
            // The beginning says whose it is.
            let data = |bytes: &[u8]| Frame::Data(Zeroizing::new(bytes[..bytes.len().min(MAX_DATA_BYTES)].to_vec()));
            for (sent, reason, outcome) in [
                (vec![start(), data(&of_bob)], StopReason::NotOwn, refused()),
                (vec![start(), data(&of_carol)], StopReason::NotOwn, refused()),
                (vec![start(), data(&earlier)], StopReason::NotOwn, refused()),
                (vec![start(), data(&[b'x'; 1024])], StopReason::Failed, interrupted()),
                (vec![start(), end()], StopReason::Failed, interrupted()),
                (vec![data(&of_bob)], StopReason::Failed, interrupted()),
                (vec![start(), start()], StopReason::Failed, interrupted()),
            ] {
                let what = format!("{sent:?}");
                let mut new = nearby.receive();
                let stranger = nearby.stranger(&new.code().await).await;
                stranger.hears_hello().await;
                let handshake = stranger.channel.handshake_hash;
                let digits = nearby.old.needs_digits().unwrap();
                let commit = digits.then(|| digits::commitment(&handshake, &[1; 32]));
                let hello = nearby.old.sign_hello(Role::Old, &handshake, commit).await.unwrap();
                stranger.say(Frame::Hello(hello)).await;
                if digits {
                    let Some(Frame::Nonce(of_new)) = stranger.hears().await else {
                        panic!("the number of the new phone");
                    };
                    stranger.say(Frame::Nonce([1; 32])).await;
                    new.asks().await;
                    let shown = digits::digits(&handshake, &[1; 32], &of_new);
                    assert!(new.migration.enter_digits(&shown).unwrap());
                }
                assert_eq!(stranger.hears().await, Some(Frame::Ready));
                for frame in sent {
                    stranger.say(frame).await;
                }
                assert_eq!(stranger.hears_all().await, [Frame::Stop(reason)], "{what}");
                assert_eq!(new.end().await, outcome, "{what}");
                is_nothing_there(&nearby).await;
            }
        }
    });
}

/// The user stops it, on either phone, wherever it is.
#[test]
fn stopping_on_either_phone_stops_both() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 940).await;
        // While the QR code is there. Nobody can use it any more.
        let mut new = nearby.receive();
        let code = new.code().await;
        new.migration.cancel();
        assert_eq!(new.end().await, stopped());
        assert_eq!(nearby.send(code).end().await, not_nearby());

        // While the user looks at the digits.
        for on_the_new_phone in [true, false] {
            let mut new = nearby.receive();
            let mut old = nearby.send(new.code().await);
            let digits = old.digits().await;
            new.asks().await;
            let stops = if on_the_new_phone { &new } else { &old };
            stops.migration.cancel();
            assert_eq!((old.end().await, new.end().await), (stopped(), stopped()));
            assert!(new.migration.enter_digits(&digits).is_err());
        }
        is_nothing_there(&nearby).await;
        assert!(nearby.others.told().is_empty());

        // In the middle: the old phone goes on as before. The new one takes
        // in nothing more until the phone that is stopped has noticed, or
        // both could be done before.
        let nearby = of_key_identity(&harness, &setup, 960).await;
        for on_the_new_phone in [true, false] {
            let (mut old, mut new, held) = nearby.halfway().await;
            if on_the_new_phone {
                new.migration.cancel();
            } else {
                old.migration.cancel();
                nearby.old_phone_stops().await;
                held.let_go();
            }
            assert_eq!((old.end().await, new.end().await), (stopped(), stopped()));
            assert_eq!(std::mem::take(&mut *lock(&nearby.others.told)), ["stop", "go on"]);
        }
        // Leaving the page is the same.
        for on_the_new_phone in [true, false] {
            let (old, new, held) = nearby.halfway().await;
            let mut stays = if on_the_new_phone {
                drop(new);
                old
            } else {
                drop(old);
                nearby.old_phone_stops().await;
                held.let_go();
                new
            };
            assert_eq!(stays.end().await, stopped());
        }

        // What came over is there, and the next time brings the rest.
        assert_ne!(room_keys(&nearby.new).await, Vec::<Json>::new());
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
        is_all_there(&nearby).await;
        // Nothing is left to be stopped.
        old.migration.cancel();
        new.migration.cancel();
        assert_eq!(
            (
                old.migration.states().count().await,
                new.migration.states().count().await
            ),
            (1, 1)
        );
    });
}

/// A phone that is logged out, or whose app is leaving, ends it wherever it
/// is. The other one hears no more than that.
#[test]
fn a_phone_that_cannot_go_on_ends_it() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        // While the QR code is there, and before that.
        let mut nearby = of_regular_account(&harness, &setup, 1140).await;
        let mut new = nearby.receive();
        let code = new.code().await;
        nearby.others_on_new.end();
        assert_eq!(new.end().await, closed());
        assert_eq!(nearby.send(code).end().await, not_nearby());
        assert_eq!(nearby.receive().end().await, closed());

        // While the user looks at the digits.
        for on_the_new_phone in [true, false] {
            (nearby.others, nearby.others_on_new) = <_>::default();
            let mut new = nearby.receive();
            let mut old = nearby.send(new.code().await);
            old.digits().await;
            new.asks().await;
            let expected = if on_the_new_phone {
                nearby.others_on_new.end();
                (interrupted(), closed())
            } else {
                nearby.others.end();
                (closed(), interrupted())
            };
            assert_eq!((old.end().await, new.end().await), expected);
            assert!(nearby.others.told().is_empty() && nearby.others_on_new.told().is_empty());
        }

        // In the middle.
        let mut nearby = of_key_identity(&harness, &setup, 1160).await;
        for on_the_new_phone in [true, false] {
            (nearby.others, nearby.others_on_new) = <_>::default();
            let (mut old, mut new, held) = nearby.halfway().await;
            let expected = if on_the_new_phone {
                nearby.others_on_new.end();
                (interrupted(), closed())
            } else {
                nearby.others.end();
                nearby.old_phone_stops().await;
                held.let_go();
                (closed(), interrupted())
            };
            assert_eq!((old.end().await, new.end().await), expected);
            assert_eq!(nearby.others.told(), ["stop", "go on"]);
            assert_eq!(nearby.others_on_new.told(), ["stop", "go on"]);
        }
    });
}

/// Nothing comes to the new phone before everything there has stopped, and the
/// old one, which stops after it, is not kept waiting for that afterwards.
#[test]
fn the_new_phone_stops_first_and_goes_on_first() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = regular_with_everything(&setup, "alice", 1180).await;
        let backup = backup_of(&alice).await;
        let new = next_phone(&setup, &alice.user_id(), 1190).await;
        let nearby = Nearby::new(&harness, &alice.identity, new);
        nearby.others_on_new.is_slow.send_replace(true);
        let mut new = nearby.receive();
        let stranger = nearby.stranger(&new.code().await).await;
        stranger.hears_hello().await;
        let handshake = stranger.channel.handshake_hash;
        let commit = digits::commitment(&handshake, &[1; 32]);
        let hello = nearby.old.sign_hello(Role::Old, &handshake, Some(commit)).await;
        stranger.say(Frame::Hello(hello.unwrap())).await;
        let Some(Frame::Nonce(of_new)) = stranger.hears().await else {
            panic!("the number of the new phone");
        };
        stranger.say(Frame::Nonce([1; 32])).await;
        new.asks().await;
        assert!(nearby.others_on_new.told().is_empty());
        let shown = digits::digits(&handshake, &[1; 32], &of_new);
        assert!(new.migration.enter_digits(&shown).unwrap());
        nearby.others_on_new.is_told().await;
        for _ in 0..1000 {
            tokio::task::yield_now().await;
        }
        let link = nearby.network.links()[0].clone();
        assert_eq!(
            link.stats(0).sent + link.stats(1).sent,
            4,
            "a hello and a number of each"
        );
        // The digits are right, and the page does not ask for them any more.
        new.until(|state| (*state == State::Connecting).then_some(())).await;
        nearby.others_on_new.is_slow.send_replace(false);
        assert_eq!(stranger.hears().await, Some(Frame::Ready));

        stranger.say(Frame::Start { about_bytes: 0 }).await;
        for bytes in backup.chunks(MAX_DATA_BYTES) {
            stranger.say(Frame::Data(Zeroizing::new(bytes.to_vec()))).await;
        }
        assert_eq!(nearby.others_on_new.told(), ["stop"]);
        stranger
            .say(Frame::End {
                left_out: 0,
                skipped: 0,
            })
            .await;
        loop {
            match stranger.hears().await {
                Some(Frame::Taken(_)) => {}
                Some(Frame::Done(imported)) => break assert_eq!(imported, ALL),
                other => panic!("not done: {other:?}"),
            }
        }
        assert_eq!(nearby.others_on_new.told(), ["stop", "go on"]);
        stranger.channel.transport.close().await;
        assert_eq!(new.end().await, Ok(ALL));
    });
}

/// The phones lose each other in the middle.
#[test]
fn a_break_in_the_middle_leaves_the_rest_for_the_next_time() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 980).await;
        let (mut old, mut new, held) = nearby.halfway().await;
        nearby.network.links()[0].disconnect();
        held.let_go();
        assert_eq!((old.end().await, new.end().await), (interrupted(), interrupted()));
        assert_eq!(nearby.others.told(), ["stop", "go on"]);

        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
        is_all_there(&nearby).await;
        assert_eq!(nearby.others.told(), ["stop", "go on", "stop"]);
    });
}

/// What waits to be sent has to wait, or the new phone could not go on with
/// it.
#[test]
fn an_old_phone_that_does_not_stop_sends_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let mut nearby = of_key_identity(&harness, &setup, 1000).await;
        nearby.others = Arc::new(Others {
            does_not_stop: true,
            ..Others::default()
        });
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let does_not_stop = failed(ErrorKind::Internal, client_codes::INTERNAL);
        assert_eq!(
            (old.end().await, new.end().await),
            (does_not_stop.clone(), interrupted())
        );
        assert_eq!(nearby.others.told(), ["stop", "go on"]);
        is_nothing_there(&nearby).await;

        // Nor does it when the new one is not ready for it.
        std::mem::swap(&mut nearby.others, &mut nearby.others_on_new);
        lock(&nearby.others_on_new.told).clear();
        nearby.others = Arc::default();
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        assert_eq!((old.end().await, new.end().await), (interrupted(), does_not_stop));
        assert_eq!(nearby.others_on_new.told(), ["stop", "go on"]);
        assert!(nearby.others.told().is_empty());
        is_nothing_there(&nearby).await;
    });
}

/// The connector of a phone that is on no local network.
struct Elsewhere;

#[async_trait]
impl LocalConnector for Elsewhere {
    async fn listen(&self, _: DeviceTarget) -> Result<Arc<dyn LocalListening>> {
        let why = "on no local network";
        Err(UsirError::new(ErrorKind::Network, transport_codes::UNREACHABLE, why))
    }

    async fn dial(&self, _: DeviceTarget, _: &LocalInvite) -> Result<LocalChannel> {
        unreachable!("only the new phone is there")
    }
}

#[test]
fn phones_that_do_not_reach_each_other_say_so() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1020).await;
        let elsewhere = NewPhone {
            connector: Arc::new(Elsewhere),
            identity: nearby.new.clone(),
            direct_chats: Chats::new(&nearby.new.archive),
            rest: nearby.others_on_new.clone(),
            site: Site::OFFICIAL,
        };
        assert_eq!(Shown::of(elsewhere.receive()).end().await, not_nearby());

        // The new phone does not notice, and its code stays good.
        let mut new = nearby.receive();
        let code = new.code().await;
        nearby.network.set_same_subnet(false);
        assert_eq!(nearby.send(code.clone()).end().await, not_nearby());
        nearby.network.set_same_subnet(true);
        nearby.network.set_reachable(false);
        assert_eq!(nearby.send(code.clone()).end().await, not_nearby());
        nearby.network.set_reachable(true);
        let mut old = nearby.send(code);
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
        is_all_there(&nearby).await;
    });
}

/// A connector with which somebody gets through at the very moment when the
/// new phone stops listening.
struct JustThen(FakeLocalNetwork);

struct Late {
    me: DeviceTarget,
    network: FakeLocalNetwork,
    listening: Arc<dyn LocalListening>,
}

#[async_trait]
impl LocalConnector for JustThen {
    async fn listen(&self, me: DeviceTarget) -> Result<Arc<dyn LocalListening>> {
        Ok(Arc::new(Late {
            listening: self.0.connector().listen(me.clone()).await?,
            network: self.0.clone(),
            me,
        }))
    }

    async fn dial(&self, _: DeviceTarget, _: &LocalInvite) -> Result<LocalChannel> {
        unreachable!("only the new phone is there")
    }
}

#[async_trait]
impl LocalListening for Late {
    fn invite(&self) -> LocalInvite {
        self.listening.invite()
    }

    async fn accepted(&self) -> Result<LocalChannel> {
        self.listening.accepted().await
    }

    async fn cancel(&self) {
        let dialed = self.network.connector().dial(self.me.clone(), &self.invite()).await;
        dialed.expect("the code is still good");
        self.listening.cancel().await;
    }
}

#[test]
fn whoever_gets_through_when_the_user_stops_is_sent_away() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1030).await;
        let new_phone = NewPhone {
            connector: Arc::new(JustThen(nearby.network.clone())),
            identity: nearby.new.clone(),
            direct_chats: Chats::new(&nearby.new.archive),
            rest: nearby.others_on_new.clone(),
            site: Site::OFFICIAL,
        };
        let mut new = Shown::of(new_phone.receive());
        new.code().await;
        new.migration.cancel();
        assert_eq!(new.end().await, stopped());
        let links = nearby.network.links();
        assert_eq!(links.iter().map(LoopbackLink::is_open).collect::<Vec<_>>(), [false]);
    });
}

/// Without the server a phone cannot tell which device is at the other end:
/// another QR code would not help.
#[test]
fn a_phone_that_cannot_ask_the_server_says_so() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 1110).await;
        let offline = failed(ErrorKind::Network, client_codes::NETWORK);
        for on_the_new_phone in [true, false] {
            let asks = harness.keys(if on_the_new_phone { &nearby.new } else { &nearby.old });
            asks.fail(Some(client_codes::NETWORK));
            let mut new = nearby.receive();
            let mut old = nearby.send(new.code().await);
            if on_the_new_phone {
                assert_eq!((old.end().await, new.end().await), (interrupted(), offline.clone()));
            } else {
                assert_eq!(old.end().await, offline);
            }
            assert!(!old.had_digits() && !new.had_digits());
            asks.fail(None);
        }
        is_nothing_there(&nearby).await;
        assert!(nearby.others.told().is_empty());
    });
}

/// What has no place in a backup stays on the old phone, and what the new one
/// cannot read is not taken: each phone tells its user of both.
#[test]
fn both_phones_count_what_does_not_come_over() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1130).await;
        // As deep as the archive has it, and a line of the backup is deeper.
        let mut deep = message("a-channel", 1000);
        if let Mutation::PutMessage(message) = &mut deep {
            message.content = (0..127).fold(json!("deep"), |inner, _| json!([inner]));
        }
        let unreadable = record("identity", "in_person/@ucarolaaaaaaaaaaa:hs1.usir.test");
        nearby.old.archive.commit(vec![deep, unreadable]).await.unwrap();
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let all = Imported { left_out: 2, ..ALL };
        assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
    });
}

/// Each QR code is good for two minutes, for as long as the page is there.
#[test]
fn an_old_code_is_no_good() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1040).await;
        let mut new = nearby.receive();
        let mut old_codes = Vec::new();
        // More often than somebody may spoil one.
        for _ in 0..5 {
            old_codes.push(new.code().await);
            let Some(State::ShowCode { expires, .. }) = new.seen.last() else {
                panic!("the code is shown");
            };
            let life = Duration::from_secs(120);
            assert_eq!(*expires, nearby.clock.now().saturating_add(life));
            nearby.pass(1, 120).await;
        }
        let code = new.code().await;
        for old_code in old_codes {
            assert_eq!(nearby.send(old_code).end().await, not_nearby());
        }
        let mut old = nearby.send(code);
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
    });
}

/// The phones wait for the user as long as it takes, though each would give
/// the other up that is silent.
#[test]
fn the_user_can_take_long_with_the_digits() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 1060).await;
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let digits = old.digits().await;
        new.asks().await;
        let link = nearby.network.links()[0].clone();
        let sent = || link.stats(0).sent + link.stats(1).sent;
        for _ in 0..24 {
            // Each waits for the other one, and for its own turn to say that
            // it is there.
            let before = sent();
            nearby.pass(4, 5).await;
            while sent() < before + 2 || link.in_flight() > 0 {
                tokio::task::yield_now().await;
            }
        }
        assert!(new.migration.enter_digits(&digits).unwrap());
        assert_eq!((old.end().await, new.end().await), (Ok(ALL), Ok(ALL)));
    });
}

/// Both phones show how far it is, and with what.
#[test]
fn both_phones_show_how_far_it_is() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1080).await;
        let more = (1000..5000).map(|n| message("c-chat", n)).collect();
        nearby.old.archive.commit(more).await.unwrap();
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let all = Imported { messages: 4700, ..ALL };
        assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
        for phone in [&old, &new] {
            let progress = phone.progress();
            assert!(progress.len() > 3, "{progress:?}");
            assert_eq!(progress[0], (0, None, Stage::Keys));
            assert_eq!(progress[progress.len() - 1].2, Stage::Messages, "{progress:?}");
            assert!(progress.is_sorted_by(|a, b| a.0 < b.0), "{progress:?}");
            assert!(progress.is_sorted_by_key(|shown| shown.2 as u8), "{progress:?}");
            assert!(progress.iter().all(|shown| shown.1.is_none()), "nobody knows");
        }
    });
}

/// The files come last, when every message is there. How many bytes they are
/// is known before.
#[test]
fn the_files_come_after_the_messages() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1400).await;
        fill_with_files(&*nearby.old.archive).await;
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let all = Imported { files: COUNTED, ..ALL };
        assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
        is_all_there(&nearby).await;
        assert!(contents(&*nearby.new.archive).await == contents(&*nearby.old.archive).await);
        for phone in [&old, &new] {
            let progress = phone.progress();
            assert!(progress.is_sorted_by(|a, b| a.0 < b.0), "{progress:?}");
            assert!(progress.is_sorted_by_key(|shown| shown.2 as u8), "{progress:?}");
            let (before, files) = progress.split_at(progress.partition_point(|shown| shown.2 != Stage::Files));
            assert!(before.iter().all(|shown| shown.1.is_none()), "{progress:?}");
            // Three MiB of them, and it was right about how many bytes there
            // are: the last ones do not show any more.
            assert!(files.len() > 8, "{progress:?}");
            assert!(files.iter().all(|shown| shown.1 == files[0].1), "{progress:?}");
            let &(done, Some(total), _) = files.last().unwrap() else {
                panic!("no total: {progress:?}");
            };
            assert!(done <= total && total - done < 256 * 1024, "{progress:?}");
        }
    });
}

/// The next time only the files come that are missing, and every message.
#[test]
fn what_the_new_phone_has_does_not_come_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1420).await;
        fill_with_files(&*nearby.old.archive).await;
        let all = Imported { files: COUNTED, ..ALL };
        // The phone has no space for the last long one.
        let archive = harness.archive(&nearby.new);
        memory(&archive).set_space(Some(SPARE + 2 * PIECE_BYTES as u64 + 710));
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let is_full = failed(ErrorKind::Conflict, backup_codes::FILES_DO_NOT_FIT);
        assert_eq!((old.end().await, new.end().await), (interrupted(), is_full));
        assert_eq!(nearby.others.told(), ["stop", "go on"]);
        let there = contents(&*nearby.new.archive).await;
        assert_eq!(there.len(), 3);
        let messages = async |identity: &DeviceIdentity| {
            let rows = rows(&*identity.archive).await.into_iter();
            rows.filter(|row| matches!(row, ArchiveRow::Message(_))).count()
        };
        assert_eq!(messages(&nearby.new).await, messages(&nearby.old).await);

        memory(&archive).set_space(None);
        let bytes = |shown: &Shown| shown.progress().last().unwrap().0;
        let mut taken = Vec::new();
        for _ in 0..2 {
            let mut new = nearby.receive();
            let mut old = nearby.send(new.code().await);
            assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
            assert!(contents(&*nearby.new.archive).await == contents(&*nearby.old.archive).await);
            taken.push(bytes(&new));
        }
        // The first time one long file and small ones, then none.
        let piece = PIECE_BYTES as u64;
        assert!((piece..2 * piece).contains(&taken[0]) && taken[1] < piece, "{taken:?}");
    });
}

/// The new phone has a made-up message with a made-up picture, from a backup
/// from before a change of the key, or one that a server gave it. The old
/// phone has the message itself, and that comes with its own picture.
#[test]
fn what_the_new_phone_is_not_certain_of_comes_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1430).await;
        let old = &*nearby.old.archive;
        for n in 1..4 {
            put(old, "c-chat", &format!("{n:06}"), FileRole::Picture, b"its own").await;
        }
        let new = &*nearby.new.archive;
        let mut there = vec![conversation("c-chat", ConversationKind::Direct, json!({}))];
        for (n, why) in [(1, Unproven::OldBackup), (2, Unproven::Doubt)] {
            let Mutation::PutMessage(mut message) = known("c-chat", n, Some(why)) else {
                unreachable!("a message");
            };
            message.content["body"] = json!("made up");
            there.push(Mutation::PutMessage(message));
        }
        // This one is the same, so its picture is as well.
        there.push(known("c-chat", 3, Some(Unproven::Doubt)));
        new.commit(there).await.unwrap();
        for (n, content) in [(1, b"made up"), (2, b"made up"), (3, b"its own")] {
            put(new, "c-chat", &format!("{n:06}"), FileRole::Picture, content).await;
        }
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let all = Imported { files: 3, ..ALL };
        assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
        assert!(contents(&*nearby.new.archive).await == contents(&*nearby.old.archive).await);
    });
}

/// The new phone says which files it has, as often as it takes, and hears how
/// many bytes the others are.
#[test]
fn the_old_phone_leaves_out_what_it_is_told() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1440).await;
        fill_with_files(&*nearby.old.archive).await;
        let mut own = OwnFiles::of(nearby.old.archive.clone());
        let mut files = Vec::new();
        while let Some(file) = own.next().await.unwrap() {
            files.push((file.name(), file.item.bytes_in_backup()));
        }
        assert_eq!(files.len() as u64, FILES);
        let meets = async || {
            let (old, stranger) = nearby.send_to(&nearby.new.this_device().unwrap()).await;
            stranger.hears_hello().await;
            let handshake = stranger.channel.handshake_hash;
            let hello = nearby.new.sign_hello(Role::New, &handshake, None).await.unwrap();
            stranger.say(Frame::Hello(hello)).await;
            (old, stranger)
        };

        let (mut old, stranger) = meets().await;
        let (there, others) = files.split_at(7);
        let names = |files: &[(FileName, u64)]| files.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        // Some that this phone does not know, and one twice.
        stranger.say(Frame::Have(names(&there[..4]))).await;
        stranger
            .say(Frame::Have([names(&there[3..]), vec![[7; 16]]].concat()))
            .await;
        stranger.say(Frame::Ready).await;
        let about_bytes = others.iter().map(|(_, bytes)| bytes).sum();
        assert_eq!(stranger.hears().await, Some(Frame::Start { about_bytes }));
        let mut body = Vec::new();
        let (left_out, skipped) = loop {
            match stranger.hears().await {
                Some(Frame::Data(bytes)) => body.extend_from_slice(&bytes),
                Some(Frame::End { left_out, skipped }) => break (left_out, skipped),
                other => panic!("not the backup: {other:?}"),
            }
        };
        // One of them is the small one of a picture.
        assert_eq!((left_out, skipped), (0, 6));
        stranger.say(Frame::Done(ALL)).await;
        assert_eq!(old.end().await, Ok(ALL));
        let there: HashSet<_> = names(there).into_iter().collect();
        let mut reader = BackupReader::from_body();
        reader.push(&body);
        reader.end();
        let mut came = Vec::new();
        while let Some(entry) = reader.next_entry().unwrap() {
            match entry {
                Entry::File(file) => came.push(file.name(kind_of(&file.conversation))),
                Entry::End => break,
                _ => {}
            }
        }
        assert_eq!(came, names(others));
        assert!(came.iter().all(|name| !there.contains(name)));

        // Not after it is ready, and not without end.
        let (mut old, stranger) = meets().await;
        stranger.say(Frame::Ready).await;
        stranger.say(Frame::Have(vec![[7; 16]])).await;
        assert_eq!(
            stranger.hears_all().await.last(),
            Some(&Frame::Stop(StopReason::Failed))
        );
        assert_eq!(old.end().await, interrupted());
        let (mut old, stranger) = meets().await;
        let says = async {
            for n in 0..=1_000_000 / MAX_NAMES as u128 {
                let names = (0..MAX_NAMES as u128).map(|m| (n * MAX_NAMES as u128 + m).to_be_bytes());
                let have = Frame::Have(names.collect()).encode().unwrap();
                // It may stop listening before the last one.
                let _ = stranger.channel.transport.send(have).await;
            }
        };
        let (heard, ()) = futures::future::join(stranger.hears_all(), says).await;
        assert_eq!(heard, [Frame::Stop(StopReason::Failed)]);
        assert_eq!(old.end().await, interrupted());
    });
}

/// It has so many that one frame cannot name them.
#[test]
fn the_new_phone_names_every_file_that_it_has() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1460).await;
        let messages = MAX_NAMES as i64 / 2 + 1;
        let archive = &*nearby.new.archive;
        let mut there = vec![conversation("c-chat", ConversationKind::Direct, json!({}))];
        there.extend((0..messages).map(|n| message("c-chat", n)));
        for n in 0..messages {
            for role in [FileRole::Voice, FileRole::Small] {
                let mut writer = archive.create_file(None).await.unwrap();
                writer.finish().await.unwrap();
                let owner = owner("c-chat", &format!("{n:06}"), role);
                there.push(Mutation::PutFile {
                    id: writer.id().clone(),
                    owner,
                });
            }
        }
        archive.commit(there).await.unwrap();
        let mut new = nearby.receive();
        let stranger = nearby.stranger(&new.code().await).await;
        stranger.hears_hello().await;
        let handshake = stranger.channel.handshake_hash;
        let hello = nearby.old.sign_hello(Role::Old, &handshake, None).await.unwrap();
        stranger.say(Frame::Hello(hello)).await;
        let mut named = Vec::new();
        let frames = loop {
            match stranger.hears().await {
                Some(Frame::Have(names)) => named.push(names),
                Some(Frame::Ready) => break named.iter().map(Vec::len).collect::<Vec<_>>(),
                other => panic!("not what it has: {other:?}"),
            }
        };
        assert_eq!(frames, [MAX_NAMES, 2]);
        let named: HashSet<_> = named.concat().into_iter().collect();
        assert_eq!(named.len(), MAX_NAMES + 2);
        let mut own = OwnFiles::of(nearby.new.archive.clone());
        while let Some(file) = own.next().await.unwrap() {
            assert!(named.contains(&file.name()));
        }
        // What it has counts as brought over, and nothing else is wrong.
        let backup = backup_of_nothing(&nearby).await;
        stranger.say(Frame::Start { about_bytes: 0 }).await;
        stranger.say(Frame::Data(Zeroizing::new(backup))).await;
        stranger
            .say(Frame::End {
                left_out: 1,
                skipped: 9,
            })
            .await;
        let expected = Imported {
            files: 9,
            left_out: 1,
            ..Imported::default()
        };
        assert_eq!(stranger.hears().await, Some(Frame::Done(expected)));
        stranger.channel.transport.close().await;
        assert_eq!(new.end().await, Ok(expected));
    });
}

/// The old phone may have so many files that it looks for a while for what is
/// missing on the new one, longer than either waits for a phone that is gone.
#[test]
fn the_old_phone_can_take_long_before_it_starts() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1500).await;
        let mut new = nearby.receive();
        let stranger = nearby.stranger(&new.code().await).await;
        stranger.hears_hello().await;
        let handshake = stranger.channel.handshake_hash;
        let hello = nearby.old.sign_hello(Role::Old, &handshake, None).await.unwrap();
        stranger.say(Frame::Hello(hello)).await;
        assert_eq!(stranger.hears().await, Some(Frame::Ready));
        for _ in 0..24 {
            nearby.pass(2, 5).await;
            stranger.say(Frame::Alive).await;
            // It goes on as well, and is still there.
            let heard = stranger.channel.transport.recv().await.unwrap().unwrap();
            assert_eq!(Frame::decode(heard), Some(Frame::Alive));
        }
        let backup = backup_of_nothing(&nearby).await;
        stranger.say(Frame::Start { about_bytes: 0 }).await;
        stranger.say(Frame::Data(Zeroizing::new(backup))).await;
        let end = Frame::End {
            left_out: 0,
            skipped: 0,
        };
        stranger.say(end).await;
        assert_eq!(stranger.hears().await, Some(Frame::Done(Imported::default())));
        stranger.channel.transport.close().await;
        assert_eq!(new.end().await, Ok(Imported::default()));
    });
}

/// Files that the old phone cannot read: the new one sees only that some are
/// not whole, and the user hears of each once.
#[test]
fn files_that_cannot_be_read_stay_on_the_old_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_key_identity(&harness, &setup, 1480).await;
        let archive = harness.archive(&nearby.old);
        let long = bytes(3 * PIECE_BYTES);
        let one = put(&*archive, "c-chat", "000001", FileRole::Picture, b"one").await;
        let two = put(&*archive, "c-chat", "000002", FileRole::Picture, &long).await;
        put(&*archive, "c-chat", "000003", FileRole::Picture, b"three").await;
        memory(&archive).damage_file(&one);
        memory(&archive).damage_file_from(&two, 2 * PIECE_BYTES as u64);
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let all = Imported {
            files: 1,
            left_out: 2,
            ..ALL
        };
        assert_eq!((old.end().await, new.end().await), (Ok(all), Ok(all)));
        assert_eq!(contents(&*nearby.new.archive).await.len(), 1);
    });
}

/// Nothing secret is in what a state looks like in a log.
#[test]
fn a_state_does_not_show_its_secrets() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let nearby = of_regular_account(&harness, &setup, 1100).await;
        let mut new = nearby.receive();
        let mut old = nearby.send(new.code().await);
        let digits = old.digits().await;
        new.asks().await;
        let link = new.seen.iter().find_map(|state| match state {
            State::ShowCode { link, .. } => link.split_once('#'),
            _ => None,
        });
        let (_, in_the_link) = link.expect("the code is shown");
        let text = format!("{:?} {:?} {:?} {:?}", new.seen, old.seen, new.migration, old.migration);
        assert!(text.contains("ShowCode") && text.contains("ShowDigits"));
        assert!(!text.contains(&digits) && !text.contains(in_the_link), "{text}");
    });
}
