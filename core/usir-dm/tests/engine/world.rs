// SPDX-License-Identifier: AGPL-3.0-only

//! Phones with the engine on one fake server. Nothing happens on its own: a
//! test syncs, lets time pass, and breaks what it wants broken.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::executor::LocalPool;
use futures::future::RemoteHandle;
use futures::stream::BoxStream;
use futures::task::LocalSpawnExt;
use futures::{FutureExt, StreamExt};
use serde_json::Value;
use usir_dm::Engine;
use usir_dm::engine::{Block, ChatChange, ChatState, ChatView, Deps, StartChat};
use usir_dm::events::{self, Request};
use usir_testkit::clock::ManualClock;
use usir_testkit::identity::{FakeIdentity, FakeIdentityNetwork};
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::{ManualConnectivity, SeededRng};
use usir_types::crypto::{CrossSigningReset, RecoverySecret};
use usir_types::identity::{IdentityProvider, ScannedIdentity, Unsealed};
use usir_types::matrix::{DeviceTarget, MatrixGateway, Session};
use usir_types::{Archive, Clock, ConversationId, CryptoGateway, MasterKey, NetworkState, Result, RoomId, UserId};

use crate::network::{Disk, Network};

/// The server and everything outside the phones.
pub struct World {
    pool: LocalPool,
    pub clock: ManualClock,
    pub server: FakeMatrix,
    pub identities: FakeIdentityNetwork,
    /// What opens the secret storage of each account.
    recovery: BTreeMap<UserId, RecoverySecret>,
    phones: u64,
}

/// One phone. Its engine is gone while the app is closed.
pub struct Phone {
    pub user: UserId,
    session: Session,
    client: Arc<FakeMatrixClient>,
    pub identity: Arc<FakeIdentity>,
    pub network: Arc<Network>,
    pub disk: Arc<Disk>,
    connectivity: Arc<ManualConnectivity>,
    rng: Arc<SeededRng>,
    app: Option<App>,
}

struct App {
    engine: Engine,
    /// Dropped, it takes the engine with it wherever it is.
    _runner: RemoteHandle<Result<()>>,
    chats: RefCell<Shown>,
}

/// The list of chats as the app builds it from the changes.
struct Shown {
    changes: BoxStream<'static, ChatChange>,
    chats: BTreeMap<ConversationId, ChatView>,
}

/// A call that is under way.
pub struct Begun<T>(Rc<RefCell<Option<T>>>);

impl<T> Begun<T> {
    /// What the call gave, once.
    pub fn answer(&self) -> Option<T> {
        self.0.borrow_mut().take()
    }
}

impl World {
    pub fn new() -> Self {
        let clock = ManualClock::default();
        Self {
            pool: LocalPool::new(),
            server: FakeMatrix::with_clock("hs1.usir.test", Arc::new(clock.clone())),
            clock,
            identities: FakeIdentityNetwork::new(),
            recovery: BTreeMap::new(),
            phones: 0,
        }
    }

    // --- Accounts ----------------------------------------------------------

    /// A device of the account `name`, without the app: a test does with it
    /// what it wants. The first one sets up the account's identity and its
    /// recovery.
    pub fn device(&mut self, name: &str) -> Arc<FakeMatrixClient> {
        let server = self.server.clone();
        let name = name.to_owned();
        let client = self.call(async move {
            let client = server.logged_in_client(&name).await;
            client.bootstrap_cross_signing().await.unwrap();
            Arc::new(client)
        });
        let user = client.session().unwrap().user_id;
        if self.recovery.contains_key(&user) {
            return client;
        }
        let secret = RecoverySecret::Key(client.generate_recovery_key().unwrap());
        let (first, opens) = (client.clone(), secret.clone());
        self.call(async move { first.enable_recovery(&opens).await.unwrap() });
        self.recovery.insert(user, secret);
        client
    }

    /// Another device of the account of `first`, which its identity vouches
    /// for as after a recovery.
    pub fn second_device(&mut self, first: &Arc<FakeMatrixClient>) -> Arc<FakeMatrixClient> {
        let (server, first) = (self.server.clone(), first.clone());
        let user = first.session().unwrap().user_id;
        let secret = self.recovery[&user].clone();
        self.call(async move {
            // The identity may be another one since.
            first.enable_recovery(&secret).await.unwrap();
            let second = server.logged_in_client(user.localpart().unwrap()).await;
            second.recover(&secret).await.unwrap();
            Arc::new(second)
        })
    }

    /// The account of `device` gets a new identity, which vouches for this
    /// device alone.
    pub fn reset_identity(&mut self, device: &Arc<FakeMatrixClient>) {
        let (server, device) = (self.server.clone(), device.clone());
        self.call(async move {
            device.start_cross_signing_reset().await.unwrap();
            let submitted = device.submit_cross_signing_reset().await.unwrap();
            let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
                panic!("the account had no identity");
            };
            let user = device.session().unwrap().user_id;
            let credential = server.reauth_credential(&user, &uia_session).unwrap();
            device.finish_cross_signing_reset(&credential).await.unwrap();
        });
    }

    /// The user of `phone` starts over with a new identity and a new recovery
    /// key, as after losing what opened the old ones. The account has another
    /// record key from then on.
    pub fn start_over(&mut self, phone: &Phone) {
        self.reset_identity(&phone.client);
        let secret = RecoverySecret::Key(phone.client.generate_recovery_key().unwrap());
        self.recovery.insert(phone.user.clone(), secret.clone());
        let (client, identity) = (phone.client.clone(), phone.identity.clone());
        self.call(async move {
            client.enable_recovery(&secret).await.unwrap();
            identity.set_up_record_key(Some(&secret)).await.unwrap();
        });
    }

    /// The phone of the account `name`, with the app open.
    pub fn phone(&mut self, name: &str) -> Phone {
        let client = self.device(name);
        self.phone_on(client)
    }

    /// The phone that `client` is the Matrix client of, with the key identity
    /// of `words` on it.
    pub fn key_phone_on(&mut self, client: Arc<FakeMatrixClient>, words: &str) -> Phone {
        let phone = self.phone_on(client);
        let (identity, words) = (phone.identity.clone(), words.to_owned());
        self.call(async move { identity.restore_key_identity(&words, "hs1.usir.test").await.unwrap() });
        phone
    }

    /// The phone that `client` is the Matrix client of, with a new archive.
    pub fn phone_on(&mut self, client: Arc<FakeMatrixClient>) -> Phone {
        self.phone_with(client, true, Arc::default())
    }

    /// The same, while the account's record key has not come to it yet.
    pub fn phone_without_record_key(&mut self, client: Arc<FakeMatrixClient>) -> Phone {
        self.phone_with(client, false, Arc::default())
    }

    /// The account's record key comes to a phone that lacks it.
    pub fn give_record_key(&mut self, phone: &Phone) {
        let (provider, secret) = (phone.identity.clone(), self.recovery[&phone.user].clone());
        self.call(async move { provider.receive_record_key(&secret).await.unwrap() });
    }

    /// The user of `old` moves to the phone that `client` is the Matrix
    /// client of, and takes the archive along.
    pub fn move_to(&mut self, client: Arc<FakeMatrixClient>, mut old: Phone) -> Phone {
        self.close(&mut old);
        self.phone_with(client, true, old.disk)
    }

    fn phone_with(&mut self, client: Arc<FakeMatrixClient>, record_key: bool, disk: Arc<Disk>) -> Phone {
        self.phones += 1;
        let session = client.session().unwrap();
        let rng = Arc::new(SeededRng::new(self.phones));
        let clock = Arc::new(self.clock.clone());
        let identity = FakeIdentity::new(&self.identities, client.clone(), clock, rng.clone());
        let identity = Arc::new(identity);
        if record_key {
            // As the app does right after it set up the recovery or used it.
            let (provider, secret) = (identity.clone(), self.recovery[&session.user_id].clone());
            self.call(async move { provider.set_up_record_key(Some(&secret)).await.unwrap() });
        }
        let mut phone = Phone {
            user: session.user_id.clone(),
            session,
            network: Arc::new(Network::new(client.clone(), identity.clone())),
            client,
            identity,
            disk,
            connectivity: Arc::new(ManualConnectivity::new(NetworkState::Other)),
            rng,
            app: None,
        };
        self.open(&mut phone);
        phone
    }

    // --- Running -----------------------------------------------------------

    /// Everything goes on until it waits for time, a sync or a gate.
    pub fn run(&mut self) {
        self.pool.run_until_stalled();
    }

    /// Begins `call` and runs.
    pub fn begin<T: 'static>(&mut self, call: impl Future<Output = T> + 'static) -> Begun<T> {
        let answer = Rc::new(RefCell::new(None));
        let begun = Begun(answer.clone());
        self.pool
            .spawner()
            .spawn_local(async move {
                let given = call.await;
                *answer.borrow_mut() = Some(given);
            })
            .unwrap();
        self.run();
        begun
    }

    /// Does `call`, which must end without time passing.
    pub fn call<T: 'static>(&mut self, call: impl Future<Output = T> + 'static) -> T {
        self.begin(call).answer().expect("the call ended")
    }

    /// Opens the app.
    pub fn open(&mut self, phone: &mut Phone) {
        let (engine, runner) = Engine::new(Deps {
            matrix: phone.network.clone(),
            identity: phone.network.clone(),
            archive: phone.disk.clone(),
            clock: Arc::new(self.clock.clone()),
            rng: phone.rng.clone(),
            connectivity: phone.connectivity.clone(),
        })
        .unwrap();
        let chats = RefCell::new(Shown {
            changes: engine.chats(),
            chats: BTreeMap::new(),
        });
        let runner = self.pool.spawner().spawn_local_with_handle(runner.run()).unwrap();
        phone.app = Some(App {
            engine,
            _runner: runner,
            chats,
        });
        self.run();
    }

    /// The app ends right now, in the middle of whatever it does, and opens
    /// again. The Matrix client forgets what it keeps only in memory, such
    /// as the key rules.
    pub fn restart(&mut self, phone: &mut Phone) {
        self.close(phone);
        self.open(phone);
    }

    /// The app ends right now.
    pub fn close(&mut self, phone: &mut Phone) {
        phone.app = None;
        let client = self.server.client();
        let session = phone.session.clone();
        phone.client = self.call(async move {
            client.restore_session(session).await.unwrap();
            Arc::new(client)
        });
        // The identity provider keeps what it remembers on the disk.
        let network = Network::new(phone.client.clone(), phone.identity.clone());
        network.set_online(phone.network.is_online());
        phone.network = Arc::new(network);
    }

    /// One sync of `phone`, unless it is offline or the app is closed.
    /// Whether it brought news.
    pub fn sync(&mut self, phone: &Phone) -> bool {
        if phone.app.is_none() || !phone.network.is_online() {
            return false;
        }
        let client = phone.client.clone();
        let items = self.call(async move { client.sync_once(Duration::ZERO).await.unwrap() });
        !items.is_empty()
    }

    /// The phones sync until none has news.
    pub fn sync_all(&mut self, phones: &[&Phone]) {
        while phones.iter().filter(|phone| self.sync(phone)).count() > 0 {}
    }

    /// Time passes, and what is due in between happens when it is due.
    pub fn pass(&mut self, duration: Duration) {
        let end = self.clock.now().saturating_add(duration);
        while self.clock.next_deadline().is_some_and(|next| next <= end) {
            self.clock.advance_to_next();
            self.run();
        }
        self.clock.set(end);
        self.run();
    }

    /// The phone loses the network, or has it again.
    pub fn set_online(&mut self, phone: &Phone, online: bool) {
        phone.network.set_online(online);
        let state = if online {
            NetworkState::Other
        } else {
            NetworkState::Offline
        };
        phone.connectivity.set(state);
        self.run();
    }

    // --- Calls of the app --------------------------------------------------

    pub fn start(&mut self, phone: &Phone, start: StartChat) -> Result<ConversationId> {
        let call = phone.starting(start);
        self.call(call)
    }

    pub fn accept(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let call = phone.accepting(chat);
        self.call(call)
    }

    pub fn decline(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.decline(&chat).await })
    }

    pub fn delete(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.delete(&chat).await })
    }

    pub fn check_peer(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.check_peer(&chat).await })
    }

    pub fn block(&mut self, phone: &Phone, user: &UserId) -> Result<()> {
        let (engine, user) = (phone.engine(), user.clone());
        self.call(async move { engine.block(user, None, true).await })
    }

    pub fn unblock(&mut self, phone: &Phone, user: &UserId) -> Result<()> {
        let (engine, user) = (phone.engine(), user.clone());
        self.call(async move { engine.unblock(user).await })
    }

    pub fn blocks(&mut self, phone: &Phone) -> Vec<Block> {
        let mut blocks = phone.engine().blocks();
        self.call(async move { blocks.next().await.unwrap() })
    }

    /// The user confirms the identity that the last check of `user` found.
    pub fn confirm(&mut self, phone: &Phone, user: &UserId) {
        let (identity, user) = (phone.identity.clone(), user.clone());
        self.call(async move {
            let check = identity.last_check(&user).await.unwrap().expect("checked before");
            identity.confirm_contact(&user, &check.shown().unwrap()).await.unwrap();
        });
    }

    /// Another module of the app checks `user`.
    pub fn check_elsewhere(&mut self, phone: &Phone, user: &UserId) {
        let (identity, user) = (phone.identity.clone(), user.clone());
        self.call(async move { identity.check_contact(&user).await.unwrap() });
    }

    /// The user scans the identity of `other` on that phone.
    pub fn verify(&mut self, phone: &Phone, other: &Phone) {
        let master_key = self.master_key(&other.user);
        let (identity, shown, user) = (phone.identity.clone(), other.identity.clone(), other.user.clone());
        self.call(async move {
            let current_key = shown.own_key_identity().await.unwrap().map(|own| own.current_key);
            let scanned = ScannedIdentity {
                master_key,
                current_key,
            };
            identity.verify_in_person(&user, &scanned).await.unwrap()
        });
    }

    // --- Shortcuts ---------------------------------------------------------

    /// `from` asks `to` for a chat, and the request arrives.
    pub fn request(&mut self, from: &Phone, to: &Phone) -> ConversationId {
        let chat = self.start(from, start(&to.user)).unwrap();
        self.sync_all(&[from, to]);
        assert_eq!(to.state(&chat), Some(ChatState::Incoming));
        chat
    }

    /// A chat of `a` and `b` that both are in.
    pub fn chat(&mut self, a: &Phone, b: &Phone) -> ConversationId {
        let chat = self.request(a, b);
        self.accept(b, &chat).unwrap();
        self.sync_all(&[a, b]);
        assert_eq!(a.state(&chat), Some(ChatState::Active));
        assert_eq!(b.state(&chat), Some(ChatState::Active));
        chat
    }

    /// `from` creates a room as a chat starts with and invites `to`, without
    /// a request.
    pub fn invite(&mut self, from: &Arc<FakeMatrixClient>, to: &UserId) -> RoomId {
        let (from, room) = (from.clone(), events::chat_room(to));
        self.call(async move { from.create_room(room).await.unwrap() })
    }

    /// `from` sends the request for `room` with `note` to every device of
    /// `to` that takes it.
    pub fn send_request(&mut self, from: &Arc<FakeMatrixClient>, to: &UserId, room: &RoomId, note: &str) {
        let request = Request {
            room_id: room.clone(),
            note: Some(note.to_owned()),
            source: None,
        };
        self.send_to_devices(from, to, request.to_content());
    }

    pub fn send_to_devices(&mut self, from: &Arc<FakeMatrixClient>, to: &UserId, content: Value) {
        let signed_by = self.master_key(to);
        let (from, to) = (from.clone(), to.clone());
        self.call(async move {
            let devices = from.devices(&to).await.unwrap();
            let targets: Vec<_> = devices
                .into_iter()
                .map(|device| DeviceTarget {
                    user_id: to.clone(),
                    device_id: device.device_id,
                })
                .collect();
            let sent = from.send_to_device(events::REQUEST, &targets, &signed_by, content);
            sent.await.unwrap();
        });
    }

    /// The master key of `user` as the server shows it.
    pub fn master_key(&mut self, user: &UserId) -> MasterKey {
        let (server, user) = (self.server.clone(), user.clone());
        self.call(async move {
            let anyone = server.logged_in_client("anyone").await;
            anyone.peer_cross_signing(&user).await.unwrap().master_key.unwrap()
        })
    }

    /// The peer record of `chat` that the server keeps for `phone`, as it is
    /// there.
    pub fn server_record(&mut self, phone: &Phone, chat: &ConversationId) -> Option<Value> {
        let (client, room) = (phone.client.clone(), room_of(chat));
        self.call(async move { client.room_account_data(&room, events::PEER_RECORD).await.unwrap() })
    }

    /// The same, opened.
    pub fn peer_record(&mut self, phone: &Phone, chat: &ConversationId) -> Option<Value> {
        let sealed = self.server_record(phone, chat)?;
        let (identity, room) = (phone.identity.clone(), room_of(chat));
        self.call(async move {
            match identity.unseal(events::PEER_RECORD_CTX, &room, &sealed).await.unwrap() {
                Unsealed::Record(record) => Some(record),
                other => panic!("the record does not open: {other:?}"),
            }
        })
    }

    /// The records of the engine in the archive of `phone` under `prefix`.
    pub fn kept(&mut self, phone: &Phone, prefix: &str) -> Vec<String> {
        let (disk, prefix) = (phone.disk.clone(), prefix.to_owned());
        let records = self.call(async move { disk.records("dm", &prefix).await.unwrap() });
        records.into_iter().map(|(key, _)| key).collect()
    }
}

impl Phone {
    pub fn engine(&self) -> Engine {
        self.app.as_ref().expect("the app is open").engine.clone()
    }

    pub fn client(&self) -> Arc<FakeMatrixClient> {
        self.client.clone()
    }

    pub fn starting(&self, start: StartChat) -> impl Future<Output = Result<ConversationId>> + 'static {
        let engine = self.engine();
        async move { engine.start_chat(start).await }
    }

    pub fn accepting(&self, chat: &ConversationId) -> impl Future<Output = Result<()>> + 'static {
        let (engine, chat) = (self.engine(), chat.clone());
        async move { engine.accept(&chat).await }
    }

    /// The chats as the app shows them.
    pub fn chats(&self) -> Vec<ChatView> {
        let mut shown = self.app.as_ref().expect("the app is open").chats.borrow_mut();
        while let Some(Some(change)) = shown.changes.next().now_or_never() {
            match change {
                ChatChange::Reset(chats) => {
                    shown.chats = chats.into_iter().map(|chat| (chat.id.clone(), chat)).collect();
                }
                ChatChange::Put(chat) => {
                    let before = shown.chats.insert(chat.id.clone(), chat.clone());
                    assert_ne!(before, Some(chat), "a change that changes nothing");
                }
                ChatChange::Removed(id) => {
                    assert!(shown.chats.remove(&id).is_some(), "{id} was not there");
                }
            }
        }
        shown.chats.values().cloned().collect()
    }

    pub fn view(&self, chat: &ConversationId) -> Option<ChatView> {
        self.chats().into_iter().find(|view| view.id == *chat)
    }

    pub fn state(&self, chat: &ConversationId) -> Option<ChatState> {
        self.view(chat).map(|view| view.state)
    }
}

/// A request to `peer` with nothing more in it.
pub fn start(peer: &UserId) -> StartChat {
    StartChat {
        peer: peer.clone(),
        name: None,
        source: None,
        note: None,
        note_via_server_confirmed: false,
    }
}

/// The same with a note.
pub fn start_with(peer: &UserId, note: &str) -> StartChat {
    StartChat {
        note: Some(note.to_owned()),
        ..start(peer)
    }
}

/// The room of a direct chat.
pub fn room_of(chat: &ConversationId) -> RoomId {
    RoomId::new(chat.as_str().strip_prefix("dm/").expect("a direct chat"))
}
