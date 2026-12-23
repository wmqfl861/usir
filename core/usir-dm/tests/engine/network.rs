// SPDX-License-Identifier: AGPL-3.0-only

//! What an engine reaches the outside through, broken as a test says: the
//! network under the gateways of one phone, and its disk.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures::channel::{mpsc, oneshot};
use futures::stream;
use futures::{FutureExt, StreamExt};
use serde_json::Value;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::identity::FakeIdentity;
use usir_testkit::matrix::FakeMatrixClient;
use usir_types::archive::{ArchiveChange, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::crypto::RecoverySecret;
use usir_types::identity::{
    IdentityCheck, IdentityEvent, MnemonicLanguage, NewKeyIdentity, OwnDeclaration, OwnKeyIdentity, ReauthPurpose,
    RecordOutcome, RecordedIdentity, ScannedIdentity, ShownIdentity, Unsealed,
};
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, KeyRule, Member, RoomEvent, Session, StateEvent, SyncItem, ToDeviceReport,
};
use usir_types::{
    Archive, BoxStream, ConversationId, DeviceId, DeviceKey, EventId, IdentityProvider, MasterKey, MatrixGateway,
    MessageId, Result, RoomId, UserId, UsirError,
};

/// The calls of the engine that ask the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Call {
    CheckContact,
    CreateRoom,
    Devices,
    Join,
    Kick,
    Leave,
    SendToDevice,
    WriteRecord,
}

/// What happens to a call.
#[derive(Clone, Debug)]
pub enum Fault {
    /// It fails with this error and does nothing.
    Refused(UsirError),
    /// The server does what was asked, but its answer gets lost.
    AnswerLost,
    /// It waits before it reaches the server.
    Held(Gate),
    /// The server does what was asked, and its answer takes its time.
    AnswerHeld(Gate),
}

/// Holds a call until it opens.
#[derive(Clone, Debug, Default)]
pub struct Gate(Arc<Mutex<GateState>>);

#[derive(Debug, Default)]
struct GateState {
    open: bool,
    waiting: Vec<oneshot::Sender<()>>,
}

impl Gate {
    pub fn open(&self) {
        let mut state = self.0.lock().unwrap();
        state.open = true;
        state.waiting.clear();
    }

    async fn pass(&self) {
        let opened = {
            let mut state = self.0.lock().unwrap();
            if state.open {
                return;
            }
            let (sender, receiver) = oneshot::channel();
            state.waiting.push(sender);
            receiver
        };
        // The gate drops the sender when it opens.
        let _ = opened.await;
    }
}

/// The gateways of one phone.
pub struct Network {
    matrix: Arc<FakeMatrixClient>,
    identity: Arc<FakeIdentity>,
    online: AtomicBool,
    faults: Mutex<BTreeMap<Call, VecDeque<Fault>>>,
    calls: Mutex<Vec<Call>>,
    listeners: Mutex<Vec<mpsc::UnboundedSender<SyncItem>>>,
    other_room: Mutex<Option<RoomId>>,
    other_creator: Mutex<Option<UserId>>,
    gone: Mutex<Vec<DeviceKey>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap()
}

impl Network {
    pub fn new(matrix: Arc<FakeMatrixClient>, identity: Arc<FakeIdentity>) -> Self {
        Self {
            matrix,
            identity,
            online: AtomicBool::new(true),
            faults: Mutex::default(),
            calls: Mutex::default(),
            listeners: Mutex::default(),
            other_room: Mutex::default(),
            other_creator: Mutex::default(),
            gone: Mutex::default(),
        }
    }

    /// The server makes something up in its next answer to a sync.
    pub fn make_up(&self, item: &SyncItem) {
        lock(&self.listeners).retain(|listener| listener.unbounded_send(item.clone()).is_ok());
    }

    /// Asked to create a room, the server gives `room` for the new one.
    pub fn give_room(&self, room: RoomId) {
        *lock(&self.other_room) = Some(room);
    }

    /// `device` was logged out: from now on the server does not list it.
    pub fn log_out(&self, device: &Arc<FakeMatrixClient>) {
        let session = device.session().unwrap();
        let listed = device.devices(&session.user_id).now_or_never().unwrap().unwrap();
        let logged_out = listed.into_iter().find(|d| d.device_id == session.device_id);
        lock(&self.gone).push(logged_out.unwrap().key.unwrap());
    }

    /// The server says from now on that `user` created every room.
    pub fn show_creator(&self, user: UserId) {
        *lock(&self.other_creator) = Some(user);
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }

    pub fn set_online(&self, online: bool) {
        self.online.store(online, Ordering::Relaxed);
    }

    /// The next `call` that has no fault yet gets `fault`.
    pub fn fault(&self, call: Call, fault: Fault) {
        lock(&self.faults).entry(call).or_default().push_back(fault);
    }

    /// The next `call` waits until the gate opens, before it reaches the
    /// server.
    pub fn hold(&self, call: Call) -> Gate {
        let gate = Gate::default();
        self.fault(call, Fault::Held(gate.clone()));
        gate
    }

    /// The answer to the next `call` waits until the gate opens.
    pub fn hold_answer(&self, call: Call) -> Gate {
        let gate = Gate::default();
        self.fault(call, Fault::AnswerHeld(gate.clone()));
        gate
    }

    /// No call has a fault any more, except those already on their way.
    pub fn clear_faults(&self) {
        lock(&self.faults).clear();
    }

    /// The calls since the last time, in order.
    pub fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *lock(&self.calls))
    }

    async fn pass<T>(&self, call: Call, step: impl Future<Output = Result<T>>) -> Result<T> {
        lock(&self.calls).push(call);
        let fault = lock(&self.faults).get_mut(&call).and_then(VecDeque::pop_front);
        if let Some(Fault::Held(gate)) = &fault {
            gate.pass().await;
        }
        if !self.is_online() {
            return Err(UsirError::network("offline"));
        }
        match fault {
            Some(Fault::Refused(error)) => Err(error),
            Some(Fault::AnswerLost) => {
                step.await?;
                Err(UsirError::network("the answer was lost"))
            }
            Some(Fault::AnswerHeld(gate)) => {
                let answer = step.await;
                gate.pass().await;
                answer
            }
            Some(Fault::Held(_)) | None => step.await,
        }
    }
}

#[async_trait]
impl MatrixGateway for Network {
    async fn create_room(&self, request: CreateRoom) -> Result<RoomId> {
        let other = lock(&self.other_room).take();
        let create = async {
            match other {
                Some(room) => Ok(room),
                None => self.matrix.create_room(request).await,
            }
        };
        self.pass(Call::CreateRoom, create).await
    }

    async fn join(&self, room: &RoomId) -> Result<()> {
        self.pass(Call::Join, self.matrix.join(room)).await
    }

    async fn leave(&self, room: &RoomId) -> Result<()> {
        self.pass(Call::Leave, self.matrix.leave(room)).await
    }

    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.pass(Call::Kick, self.matrix.kick(room, user, reason)).await
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        let mut devices = self.pass(Call::Devices, self.matrix.devices(user)).await?;
        let gone = lock(&self.gone);
        devices.retain(|device| device.key.as_ref().is_none_or(|key| !gone.contains(key)));
        Ok(devices)
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<ToDeviceReport> {
        let send = self.matrix.send_to_device(event_type, targets, signed_by, content);
        self.pass(Call::SendToDevice, send).await
    }

    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        let write = self.matrix.set_room_account_data(room, event_type, content);
        self.pass(Call::WriteRecord, write).await
    }

    // What needs no network.

    fn session(&self) -> Option<Session> {
        self.matrix.session()
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        let (listener, made_up) = mpsc::unbounded();
        lock(&self.listeners).push(listener);
        stream::select(MatrixGateway::subscribe(self.matrix.as_ref()), made_up).boxed()
    }

    async fn room_creator(&self, room: &RoomId) -> Result<Option<UserId>> {
        let other = lock(&self.other_creator).clone();
        match other {
            Some(user) => Ok(Some(user)),
            None => self.matrix.room_creator(room).await,
        }
    }

    async fn members(&self, room: &RoomId) -> Result<Vec<Member>> {
        self.matrix.members(room).await
    }

    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()> {
        self.matrix.set_key_rule(room, rule).await
    }

    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.matrix.key_rule(room)
    }

    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        self.matrix.state(room, event_type, state_key).await
    }

    // What this part of the engine does not call.

    async fn login_with_token(&self, _: &str, _: &DeviceId) -> Result<Session> {
        unused()
    }

    async fn restore_session(&self, _: Session) -> Result<()> {
        unused()
    }

    async fn sync_once(&self, _: Duration) -> Result<Vec<SyncItem>> {
        unused()
    }

    async fn invite(&self, _: &RoomId, _: &UserId) -> Result<()> {
        unused()
    }

    async fn join_via(&self, _: &RoomId, _: &[String]) -> Result<()> {
        unused()
    }

    async fn knock(&self, _: &RoomId, _: &[String], _: Option<&str>) -> Result<()> {
        unused()
    }

    async fn ban(&self, _: &RoomId, _: &UserId, _: Option<&str>) -> Result<()> {
        unused()
    }

    async fn unban(&self, _: &RoomId, _: &UserId, _: Option<&str>) -> Result<()> {
        unused()
    }

    async fn room_state(&self, _: &RoomId) -> Result<Vec<RoomEvent>> {
        unused()
    }

    async fn send_state(&self, _: &RoomId, _: StateEvent) -> Result<EventId> {
        unused()
    }

    async fn send_message(&self, _: &RoomId, _: &str, _: Value) -> Result<EventId> {
        unused()
    }

    async fn room_account_data(&self, _: &RoomId, _: &str) -> Result<Option<Value>> {
        unused()
    }

    async fn profile_field(&self, _: &UserId, _: &str) -> Result<Option<Value>> {
        unused()
    }

    async fn set_profile_field(&self, _: &str, _: Option<Value>) -> Result<()> {
        unused()
    }
}

#[async_trait]
impl IdentityProvider for Network {
    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck> {
        self.pass(Call::CheckContact, self.identity.check_contact(user)).await
    }

    async fn seal(&self, ctx: &str, room: &RoomId, record: &Value) -> Result<Value> {
        self.identity.seal(ctx, room, record).await
    }

    async fn last_check(&self, user: &UserId) -> Result<Option<IdentityCheck>> {
        self.identity.last_check(user).await
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        IdentityProvider::subscribe(self.identity.as_ref())
    }

    // What this part of the engine does not call.

    async fn create_key_identity(&self, _: &str, _: MnemonicLanguage) -> Result<NewKeyIdentity> {
        unused()
    }

    async fn restore_key_identity(&self, _: &str, _: &str) -> Result<OwnKeyIdentity> {
        unused()
    }

    async fn own_key_identity(&self) -> Result<Option<OwnKeyIdentity>> {
        unused()
    }

    async fn forget_key_identity(&self) -> Result<()> {
        unused()
    }

    async fn discard_unreadable_key_identity(&self) -> Result<()> {
        unused()
    }

    async fn sign_key_login(&self, _: &[u8; 32]) -> Result<Value> {
        unused()
    }

    async fn sign_key_reauth(&self, _: &[u8; 32], _: ReauthPurpose) -> Result<Value> {
        unused()
    }

    async fn publish_declaration(&self) -> Result<()> {
        unused()
    }

    async fn check_own_declaration(&self) -> Result<OwnDeclaration> {
        unused()
    }

    async fn confirm_contact(&self, _: &UserId, _: &ShownIdentity) -> Result<IdentityCheck> {
        unused()
    }

    async fn verify_in_person(&self, _: &UserId, _: &ScannedIdentity) -> Result<IdentityCheck> {
        unused()
    }

    async fn remember_peer_record(&self, _: &UserId, _: &RecordedIdentity) -> Result<RecordOutcome> {
        unused()
    }

    async fn recovery_secret(&self) -> Result<RecoverySecret> {
        unused()
    }

    async fn set_up_record_key(&self, _: Option<&RecoverySecret>) -> Result<()> {
        unused()
    }

    async fn receive_record_key(&self, _: &RecoverySecret) -> Result<()> {
        unused()
    }

    async fn unseal(&self, _: &str, _: &RoomId, _: &Value) -> Result<Unsealed> {
        unused()
    }
}

fn unused<T>() -> Result<T> {
    panic!("the engine has no use for this call yet")
}

/// The archive of one phone, on a disk that may be full.
#[derive(Default)]
pub struct Disk {
    archive: MemoryArchive,
    full: AtomicBool,
}

impl Disk {
    /// From now on nothing can be written, or it can again.
    pub fn set_full(&self, full: bool) {
        self.full.store(full, Ordering::Relaxed);
    }
}

#[async_trait]
impl Archive for Disk {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        if self.full.load(Ordering::Relaxed) {
            return Err(UsirError::internal("the disk is full"));
        }
        self.archive.commit(mutations).await
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        self.archive.conversation(id).await
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        self.archive.conversations().await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        self.archive.message(conversation, id).await
    }

    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        self.archive.messages(conversation, window).await
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        self.archive.unread(conversation).await
    }

    async fn total_unread(&self) -> Result<u64> {
        self.archive.total_unread().await
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        self.archive.setting(key).await
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        self.archive.record(module, key).await
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        self.archive.records(module, prefix).await
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.archive.changes()
    }
}
