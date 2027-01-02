// SPDX-License-Identifier: AGPL-3.0-only

//! What an engine reaches the outside through, broken as a test says: the
//! network under the gateways of one phone, and its disk.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::future::ready;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures::channel::{mpsc, oneshot};
use futures::stream;
use futures::{FutureExt, StreamExt, TryStreamExt};
use serde_json::{Value, json};
use usir_dm::delivery::MSG;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::identity::FakeIdentity;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::server_api::FakeServerApi;
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationRecord, FileReader, FileRecord, FileWriter, Imported, MessageRecord,
    Mutation, Window,
};
use usir_types::crypto::RecoverySecret;
use usir_types::identity::{
    IdentityCheck, IdentityEvent, MnemonicLanguage, NewKeyIdentity, OwnDeclaration, OwnKeyIdentity, ROTATION_NOTICE,
    ReauthPurpose, RecordOutcome, RecordedIdentity, RotationNotice, ScannedIdentity, ShownIdentity, Unsealed,
    codes as identity_codes,
};
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, EventEncryption, GapPage, KeyRule, Member, RoomEvent, Session, StateEvent,
    SyncItem, TimelineGap, ToDeviceReport, codes,
};
use usir_types::media::{MediaClaim, MediaDeclaration, MediaDownload, MediaStream, MediaUri};
use usir_types::push::{PushRule, PushRuleKind};
use usir_types::server_api::ServerAddress;
use usir_types::{
    Archive, BoxStream, Clock, ConversationId, DeviceId, DeviceKey, ErrorKind, EventId, FileId, IdentityProvider,
    MasterKey, MatrixGateway, MessageId, PushRules, Result, RoomCreation, RoomId, RoomKeyId, ServerApi, Timestamp,
    UserId, UsirError,
};

use crate::world::Lets;

/// The calls of the engine that ask the server, and those of what takes the
/// files of messages there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Call {
    CheckContact,
    CompleteMembers,
    ConfirmFile,
    CreateRoom,
    DeclareFile,
    Devices,
    DownloadFile,
    Event,
    FillGap,
    Join,
    Kick,
    Leave,
    Nudge,
    ReadPushRule,
    ReadRecord,
    Redact,
    ReleaseFile,
    RemovePushRule,
    ReserveFile,
    SendMessage,
    SendToDevice,
    UploadFile,
    WriteIgnoreList,
    WritePushRule,
    WriteRecord,
}

impl Call {
    fn is_about_push_rules(self) -> bool {
        matches!(self, Self::ReadPushRule | Self::RemovePushRule | Self::WritePushRule)
    }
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

/// What becomes of the messages that the server gives.
#[derive(Debug, Default)]
struct Mail {
    /// The device that gets them.
    device: Option<DeviceId>,
    /// The server deletes them before the phone gets them.
    expires: bool,
    expired: BTreeSet<EventId>,
    /// They come before their keys.
    locked: bool,
    without_key: BTreeMap<EventId, RoomId>,
    /// Why servers take their accounts out of rooms.
    cause: Option<Value>,
}

impl Mail {
    fn on_sync(&mut self, item: SyncItem) -> Option<SyncItem> {
        match item {
            SyncItem::Timeline(event) => self.deliver(event).map(SyncItem::Timeline),
            item => Some(item),
        }
    }

    fn deliver(&mut self, mut event: RoomEvent) -> Option<RoomEvent> {
        if let Some(cause) = self.cause.clone().filter(|_| event.event_type == "m.room.member") {
            event.content["org.usir.cause"] = cause;
        }
        let may_be_one = event.event_type == MSG || event.encryption == EventEncryption::UnableToDecrypt;
        if self.expires && may_be_one {
            self.expired.insert(event.event_id.clone());
        }
        if self.expired.contains(&event.event_id) {
            return None;
        }
        // The device can always open what it sent itself.
        let lacks_key = match &event.encryption {
            EventEncryption::Decrypted { sender_device, .. } => *sender_device != self.device,
            EventEncryption::Plain | EventEncryption::UnableToDecrypt => false,
        };
        if self.locked && lacks_key {
            self.without_key.insert(event.event_id.clone(), event.room_id.clone());
        }
        Some(self.open(event))
    }

    /// The event as the phone can read it.
    fn open(&self, mut event: RoomEvent) -> RoomEvent {
        if self.without_key.contains_key(&event.event_id) {
            event.event_type = "m.room.encrypted".to_owned();
            event.content = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
            event.encryption = EventEncryption::UnableToDecrypt;
        }
        event
    }
}

/// The rooms that a device knows. A new one learns them from its first sync,
/// which leaves out the rooms that the account is not in any more.
#[derive(Debug, Default)]
struct Rooms {
    known: BTreeSet<RoomId>,
    /// Those that a sync brought: only then the device knows who created
    /// them.
    synced: BTreeSet<RoomId>,
}

/// The devices that the server knows no longer, for all phones.
pub type LoggedOut = Arc<Mutex<HashSet<DeviceTarget>>>;

/// How often accounts replaced their key that have no key identity, for all
/// phones ([`Network::replace_key`]).
pub type Replaced = Arc<Mutex<BTreeMap<UserId, u32>>>;

/// What tells the phones of a peer that the account of this one has replaced
/// its key, as the engine sent it.
#[derive(Clone, Debug)]
pub struct Notice {
    pub to: UserId,
    /// How often it had by then.
    pub rotations: u32,
    is_taken: Arc<AtomicBool>,
}

impl Notice {
    /// Whether the server has it for one of those phones by now.
    pub fn is_taken(&self) -> bool {
        self.is_taken.load(Ordering::Relaxed)
    }
}

/// Who hears of the room keys that a phone gets.
type KeyListener = mpsc::UnboundedSender<Vec<(RoomId, RoomKeyId)>>;

/// The gateways of one phone.
pub struct Network {
    matrix: Arc<FakeMatrixClient>,
    server: FakeMatrix,
    identity: Arc<FakeIdentity>,
    /// What stands beside the homeserver.
    modules: Arc<FakeServerApi>,
    /// The server has said what time it is, since the app began.
    knows_time: AtomicBool,
    online: AtomicBool,
    /// The device cannot read what it stored about rooms.
    unreadable: AtomicBool,
    /// The server gives the member list of a room to anyone.
    public_lists: AtomicBool,
    faults: Mutex<BTreeMap<Call, VecDeque<Fault>>>,
    calls: Mutex<Vec<Call>>,
    push_rule_calls: Mutex<Vec<Call>>,
    listeners: Mutex<Vec<mpsc::UnboundedSender<SyncItem>>>,
    key_listeners: Mutex<Vec<KeyListener>>,
    other_room: Mutex<Option<RoomId>>,
    other_creator: Mutex<Option<UserId>>,
    logged_out: LoggedOut,
    replaced: Replaced,
    /// How many of those replacements the identity provider has a notice of.
    declared: AtomicU32,
    /// Who hears of that.
    identity_listeners: Mutex<Vec<mpsc::UnboundedSender<IdentityEvent>>>,
    /// The notices that the engine got from it.
    given: Mutex<Vec<RotationNotice>>,
    /// Those that it sent.
    notices: Arc<Mutex<Vec<Notice>>>,
    /// The devices of others that the list of this one lacks, and until how
    /// many of its syncs are over.
    unlisted: Arc<Mutex<BTreeMap<DeviceKey, usize>>>,
    /// The rooms of the account that the server does not tell this phone of,
    /// with what the syncs would have brought.
    hidden: Arc<Mutex<BTreeMap<RoomId, Vec<SyncItem>>>>,
    mail: Arc<Mutex<Mail>>,
    rooms: Arc<Mutex<Rooms>>,
    /// What the engine put into rooms and their account data.
    in_rooms: Mutex<Vec<Value>>,
    /// What it sent to devices, with the types.
    to_devices: Mutex<Vec<(String, Value)>>,
    /// The messages that it gave to the server, with their rooms.
    posts: Mutex<Vec<(RoomId, MessageId)>>,
    /// Those of them whose files were not there yet.
    early: Mutex<Vec<MessageId>>,
    nudges: Mutex<Vec<RoomId>>,
    /// The copies that the server took of them, whatever it answered.
    copies: Arc<Mutex<Vec<(RoomId, MessageId, EventId)>>>,
    /// How many bytes of files go to the server in a second, or come from
    /// there, and by which clock. `None` when they take no time.
    file_speed: Arc<Mutex<Option<(u64, Arc<dyn Clock>)>>>,
    /// How often the engine had something sealed.
    seals: AtomicUsize,
    /// The identity provider waits for the record key of the account.
    waits_for_record_key: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap()
}

/// The room that `item` is about.
fn room_of(item: &SyncItem) -> Option<&RoomId> {
    match item {
        SyncItem::Timeline(event) | SyncItem::State(event) => Some(&event.room_id),
        SyncItem::Gap { room_id, .. }
        | SyncItem::Gone { room_id }
        | SyncItem::Invited { room_id, .. }
        | SyncItem::Knocked { room_id }
        | SyncItem::Members { room_id }
        | SyncItem::RoomAccountData { room_id, .. } => Some(room_id),
        SyncItem::KeyRuleAlert(_)
        | SyncItem::OwnDevices
        | SyncItem::PushRules
        | SyncItem::PeerDevices { .. }
        | SyncItem::ToDevice(_) => None,
    }
}

impl Network {
    pub fn new(
        server: FakeMatrix,
        matrix: Arc<FakeMatrixClient>,
        identity: Arc<FakeIdentity>,
        modules: Arc<FakeServerApi>,
        logged_out: LoggedOut,
        replaced: Replaced,
    ) -> Self {
        let mail = Mail {
            device: matrix.session().map(|session| session.device_id),
            ..Mail::default()
        };
        Self {
            matrix,
            server,
            identity,
            modules,
            knows_time: AtomicBool::new(true),
            online: AtomicBool::new(true),
            unreadable: AtomicBool::new(false),
            public_lists: AtomicBool::new(false),
            faults: Mutex::default(),
            calls: Mutex::default(),
            push_rule_calls: Mutex::default(),
            listeners: Mutex::default(),
            key_listeners: Mutex::default(),
            other_room: Mutex::default(),
            other_creator: Mutex::default(),
            logged_out,
            replaced,
            declared: AtomicU32::new(0),
            identity_listeners: Mutex::default(),
            given: Mutex::default(),
            notices: Arc::default(),
            unlisted: Arc::default(),
            hidden: Arc::default(),
            mail: Arc::new(Mutex::new(mail)),
            rooms: Arc::default(),
            in_rooms: Mutex::default(),
            to_devices: Mutex::default(),
            posts: Mutex::default(),
            early: Mutex::default(),
            nudges: Mutex::default(),
            copies: Arc::default(),
            file_speed: Arc::default(),
            seals: AtomicUsize::new(0),
            waits_for_record_key: AtomicBool::new(false),
        }
    }

    /// The same network once the app opens again. Nobody has looked yet at the
    /// last of what the app gave to the server.
    pub fn after(before: &Self, matrix: Arc<FakeMatrixClient>, identity: Arc<FakeIdentity>) -> Self {
        Self {
            knows_time: AtomicBool::new(false),
            online: AtomicBool::new(before.is_online()),
            unlisted: before.unlisted.clone(),
            hidden: before.hidden.clone(),
            mail: before.mail.clone(),
            rooms: before.rooms.clone(),
            copies: before.copies.clone(),
            notices: before.notices.clone(),
            waits_for_record_key: AtomicBool::new(before.waits_for_record_key.load(Ordering::Relaxed)),
            in_rooms: Mutex::new(before.take_in_rooms()),
            posts: Mutex::new(before.take_posts()),
            early: Mutex::new(before.take_early()),
            file_speed: before.file_speed.clone(),
            ..Self::new(
                before.server.clone(),
                matrix,
                identity,
                before.modules.clone(),
                before.logged_out.clone(),
                before.replaced.clone(),
            )
        }
    }

    /// From now on the server deletes the messages for this phone before it
    /// gets them, or it does so no longer.
    pub fn expire_messages(&self, expire: bool) {
        lock(&self.mail).expires = expire;
    }

    /// From now on the server says `cause` in every membership event.
    pub fn name_cause(&self, cause: Value) {
        lock(&self.mail).cause = Some(cause);
    }

    /// From now on messages come before their keys.
    pub fn hold_keys(&self) {
        lock(&self.mail).locked = true;
    }

    /// The keys of the messages so far never come. Those of later ones do.
    pub fn lose_keys(&self) {
        lock(&self.mail).locked = false;
    }

    /// The keys of all messages are there.
    pub fn bring_keys(&self) {
        let mut mail = lock(&self.mail);
        mail.locked = false;
        let rooms: BTreeSet<_> = std::mem::take(&mut mail.without_key).into_values().collect();
        drop(mail);
        let keys: Vec<_> = rooms.into_iter().map(|room| (room, RoomKeyId::new("key"))).collect();
        for listener in lock(&self.key_listeners).iter() {
            // The engine may be gone.
            let _ = listener.unbounded_send(keys.clone());
        }
    }

    /// The content of the last message to a device.
    pub fn last_to_device(&self) -> Option<Value> {
        lock(&self.to_devices).last().map(|(_, content)| content.clone())
    }

    /// The messages to devices since the last time, with their types.
    pub fn take_to_devices(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *lock(&self.to_devices))
    }

    /// The notices of a replaced key that the engine sent since the last time.
    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *lock(&self.notices))
    }

    /// The account replaces its key, although it is no key identity: for the
    /// engine only the notice counts. The identity provider has it once it
    /// sees the new key in the profile, which is with the next sync here, and
    /// so with the first one of each run of the app.
    pub fn replace_key(&self) {
        *lock(&self.replaced).entry(self.user()).or_default() += 1;
    }

    fn user(&self) -> UserId {
        self.matrix.session().expect("logged in").user_id
    }

    /// How often the account did.
    pub fn replacements(&self) -> u32 {
        lock(&self.replaced).get(&self.user()).copied().unwrap_or_default()
    }

    fn look_at_profile(&self) {
        let replacements = self.replacements();
        if self.declared.swap(replacements, Ordering::Relaxed) != replacements {
            let declared = IdentityEvent::RotationDeclared;
            lock(&self.identity_listeners).retain(|listener| listener.unbounded_send(declared.clone()).is_ok());
        }
    }

    /// What the identity provider has of such replacements, of which there was
    /// one. While the key is replaced once more, that is nothing.
    fn notice_of_replacements(&self) -> Option<RotationNotice> {
        let rotations = self.declared.load(Ordering::Relaxed);
        (rotations > 0 && rotations == self.replacements()).then(|| RotationNotice {
            rotations,
            content: json!({ "v": 1, "user_id": self.user(), "rotations": rotations }),
        })
    }

    /// Notes that the engine sends `content` to `targets`, and gives what says
    /// whether the server took it.
    fn note_notice(&self, targets: &[DeviceTarget], content: &Value) -> Arc<AtomicBool> {
        let given = lock(&self.given);
        let notice = given.iter().find(|notice| notice.content == *content);
        let users: BTreeSet<_> = targets.iter().map(|target| &target.user_id).collect();
        let [to] = Vec::from_iter(users)[..] else {
            panic!("a notice to {targets:?}");
        };
        let is_taken = Arc::new(AtomicBool::new(false));
        lock(&self.notices).push(Notice {
            to: to.clone(),
            rotations: notice.expect("the identity provider gave it").rotations,
            is_taken: is_taken.clone(),
        });
        is_taken
    }

    /// What the engine put into rooms and their account data since the last
    /// time.
    pub fn take_in_rooms(&self) -> Vec<Value> {
        std::mem::take(&mut *lock(&self.in_rooms))
    }

    /// The messages among that.
    pub fn take_messages(&self) -> Vec<Value> {
        let mut messages = self.take_in_rooms();
        messages.retain(|content| content["org.usir.dm"]["id"].is_string());
        messages
    }

    /// The messages that the engine gave to the server since the last time,
    /// with their rooms.
    pub fn take_posts(&self) -> Vec<(RoomId, MessageId)> {
        std::mem::take(&mut *lock(&self.posts))
    }

    /// Those that it gave to the server before their files.
    pub fn take_early(&self) -> Vec<MessageId> {
        std::mem::take(&mut *lock(&self.early))
    }

    /// How often the engine had something sealed, since the last time.
    pub fn take_seals(&self) -> usize {
        self.seals.swap(0, Ordering::Relaxed)
    }

    /// The rooms that the engine wanted to nudge somebody in, since the last
    /// time.
    pub fn take_nudges(&self) -> Vec<RoomId> {
        std::mem::take(&mut *lock(&self.nudges))
    }

    /// The copies of the messages of this phone in `room` that the server
    /// took since the phone is there.
    pub fn copies_in(&self, room: &RoomId) -> Vec<(MessageId, EventId)> {
        let copies = lock(&self.copies);
        let there = copies.iter().filter(|(copy_in, ..)| copy_in == room);
        there
            .map(|(_, message, event)| (message.clone(), event.clone()))
            .collect()
    }

    /// A sync of the device brought `items`, and the device takes in what they
    /// say about rooms before it gives them to anyone.
    pub fn synced(&self, items: &[SyncItem]) {
        // The app hears more from its server around then.
        self.knows_time.store(true, Ordering::Relaxed);
        lock(&self.unlisted).retain(|_, syncs| {
            *syncs -= 1;
            *syncs > 0
        });
        let mut hidden = lock(&self.hidden);
        for item in items {
            if let Some(held_back) = room_of(item).and_then(|room| hidden.get_mut(room)) {
                held_back.push(item.clone());
            }
        }
        drop(hidden);
        self.learn_rooms(items);
        self.look_at_profile();
    }

    /// The device's list of the devices of others lacks `device` until
    /// `syncs` of its syncs are over.
    pub fn list_late(&self, device: DeviceKey, syncs: usize) {
        lock(&self.unlisted).insert(device, syncs);
    }

    /// The server does not tell this phone that the account is in `room`.
    pub fn hide(&self, room: RoomId) {
        lock(&self.hidden).entry(room).or_default();
    }

    /// The next sync brings `room` and what happened there.
    pub fn show(&self, room: &RoomId) {
        let held_back = lock(&self.hidden).remove(room).expect("it was hidden");
        held_back.iter().for_each(|item| self.make_up(item));
    }

    /// From now on the server gives the member list of a room also to an
    /// account that is not in it.
    pub fn publish_lists(&self) {
        self.public_lists.store(true, Ordering::Relaxed);
    }

    /// Whether the device cannot read what it stored about rooms.
    pub fn set_unreadable(&self, unreadable: bool) {
        self.unreadable.store(unreadable, Ordering::Relaxed);
    }

    /// Whether the identity provider says that the record key is to come.
    pub fn set_waits_for_record_key(&self, waits: bool) {
        self.waits_for_record_key.store(waits, Ordering::Relaxed);
    }

    fn check_record_key(&self) -> Result<()> {
        match self.waits_for_record_key.load(Ordering::Relaxed) {
            true => Err(UsirError::new(
                ErrorKind::NotFound,
                identity_codes::RECORD_KEY_PENDING,
                "the record key is still to come",
            )),
            false => Ok(()),
        }
    }

    fn learn_rooms(&self, items: &[SyncItem]) {
        let (mut rooms, hidden) = (lock(&self.rooms), lock(&self.hidden));
        for item in items {
            let room = match item {
                SyncItem::Timeline(event) | SyncItem::State(event) => &event.room_id,
                SyncItem::Invited { room_id, .. } => room_id,
                _ => continue,
            };
            if !hidden.contains_key(room) {
                rooms.known.insert(room.clone());
                rooms.synced.insert(room.clone());
            }
        }
    }

    /// The server makes something up in its next answer to a sync.
    pub fn make_up(&self, item: &SyncItem) {
        self.learn_rooms(std::slice::from_ref(item));
        lock(&self.listeners).retain(|listener| listener.unbounded_send(item.clone()).is_ok());
    }

    /// Asked to create a room, the server gives `room` for the new one.
    pub fn give_room(&self, room: RoomId) {
        *lock(&self.other_room) = Some(room);
    }

    /// The server says from now on that `user` created every room.
    pub fn show_creator(&self, user: UserId) {
        *lock(&self.other_creator) = Some(user);
    }

    /// From now on so many bytes of a file go to the server in a second, or
    /// come from there.
    pub fn set_file_speed(&self, speed: Option<u64>, clock: Arc<dyn Clock>) {
        *lock(&self.file_speed) = speed.map(|speed| (speed, clock));
    }

    /// The bytes of a file on their way at that speed.
    fn on_the_way(&self, bytes: MediaStream) -> MediaStream {
        let speed = self.file_speed.clone();
        let slowly = move |piece: Vec<u8>| {
            let speed = lock(&speed).clone();
            async move {
                if let Some((speed, clock)) = speed {
                    let takes = piece.len() as u64 * 1000 / speed.max(1);
                    clock.sleep(Duration::from_millis(takes)).await;
                }
                Ok(piece)
            }
        };
        bytes.and_then(slowly).boxed()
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

    /// The calls since the last time, in order, but for those about push
    /// rules: the engine has some whenever the app opens.
    pub fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *lock(&self.calls))
    }

    /// Those about push rules.
    pub fn take_push_rule_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *lock(&self.push_rule_calls))
    }

    /// How many calls [`Network::take_calls`] would give.
    pub fn calls(&self) -> usize {
        lock(&self.calls).len()
    }

    fn require_known(&self, room: &RoomId) -> Result<()> {
        let known = lock(&self.rooms).known.contains(room);
        known
            .then_some(())
            .ok_or_else(|| UsirError::not_found("this device does not know the room"))
    }

    async fn pass<T>(&self, call: Call, step: impl Future<Output = Result<T>>) -> Result<T> {
        let calls = if call.is_about_push_rules() {
            &self.push_rule_calls
        } else {
            &self.calls
        };
        lock(calls).push(call);
        let fault = lock(&self.faults).get_mut(&call).and_then(VecDeque::pop_front);
        if let Some(Fault::Held(gate)) = &fault {
            gate.pass().await;
        }
        if !self.is_online() {
            let code = match call {
                Call::SendMessage | Call::Nudge => codes::NOT_SENT,
                _ => "TEST_OFFLINE",
            };
            return Err(UsirError::new(ErrorKind::Network, code, "offline"));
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
        let state = request.initial_state.iter().map(|event| event.content.clone());
        lock(&self.in_rooms).extend(state);
        let other = lock(&self.other_room).take();
        let create = async {
            match other {
                Some(room) => Ok(room),
                None => self.matrix.create_room(request).await,
            }
        };
        let room = self.pass(Call::CreateRoom, create).await?;
        lock(&self.rooms).known.insert(room.clone());
        Ok(room)
    }

    async fn join_via(&self, room: &RoomId, via: &[String]) -> Result<()> {
        self.pass(Call::Join, self.matrix.join_via(room, via)).await?;
        lock(&self.rooms).known.insert(room.clone());
        Ok(())
    }

    async fn leave(&self, room: &RoomId) -> Result<()> {
        self.require_known(room)?;
        self.pass(Call::Leave, self.matrix.leave(room)).await
    }

    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.require_known(room)?;
        self.pass(Call::Kick, self.matrix.kick(room, user, reason)).await
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        let list = async {
            let mut devices = self.matrix.devices(user).await?;
            let (logged_out, unlisted) = (lock(&self.logged_out), lock(&self.unlisted));
            devices.retain(|device| {
                let target = DeviceTarget {
                    user_id: device.user_id.clone(),
                    device_id: device.device_id.clone(),
                };
                let is_late = device.key.as_ref().is_some_and(|key| unlisted.contains_key(key));
                !logged_out.contains(&target) && !is_late
            });
            Ok(devices)
        };
        self.pass(Call::Devices, list).await
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<ToDeviceReport> {
        lock(&self.to_devices).push((event_type.to_owned(), content.clone()));
        let notice = (event_type == ROTATION_NOTICE).then(|| self.note_notice(targets, &content));
        let send = async {
            let gone = |target: &DeviceTarget| lock(&self.logged_out).contains(target);
            let (gone, there): (Vec<_>, Vec<_>) = targets.iter().cloned().partition(gone);
            let mut report = self
                .matrix
                .send_to_device(event_type, &there, signed_by, content)
                .await?;
            report.failed.extend(gone);
            if let Some(is_taken) = notice {
                is_taken.store(report.failed.len() < targets.len(), Ordering::Relaxed);
            }
            Ok(report)
        };
        self.pass(Call::SendToDevice, send).await
    }

    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId> {
        assert_eq!(event_type, MSG);
        self.require_known(room)?;
        lock(&self.in_rooms).push(content.clone());
        let id = MessageId::new(content["org.usir.dm"]["id"].as_str().expect("the ID of the message"));
        let places = [&content["file"]["url"], &content["info"]["thumbnail_file"]["url"]];
        let is_there = |url| self.server.file_at(&MediaUri::parse(url).unwrap()).is_some();
        if !places.into_iter().filter_map(Value::as_str).all(is_there) {
            lock(&self.early).push(id.clone());
        }
        lock(&self.posts).push((room.clone(), id.clone()));
        let send = async {
            let event = self.matrix.send_message(room, event_type, content).await?;
            lock(&self.copies).push((room.clone(), id, event.clone()));
            Ok(event)
        };
        self.pass(Call::SendMessage, send).await
    }

    async fn redact(&self, room: &RoomId, event: &EventId) -> Result<()> {
        self.require_known(room)?;
        self.pass(Call::Redact, self.matrix.redact(room, event)).await
    }

    async fn nudge(&self, room: &RoomId) -> Result<()> {
        self.require_known(room)?;
        lock(&self.nudges).push(room.clone());
        self.pass(Call::Nudge, self.matrix.nudge(room)).await
    }

    async fn event(&self, room: &RoomId, event: &EventId) -> Result<RoomEvent> {
        self.require_known(room)?;
        let found = self.pass(Call::Event, self.matrix.event(room, event)).await?;
        let mail = lock(&self.mail);
        if mail.expired.contains(event) {
            return Err(UsirError::not_found("the server deleted it"));
        }
        Ok(mail.open(found))
    }

    async fn look_again(&self, event: &RoomEvent) -> Result<RoomEvent> {
        self.require_known(&event.room_id)?;
        let now = self.matrix.look_again(event).await?;
        Ok(lock(&self.mail).open(now))
    }

    fn room_keys(&self) -> BoxStream<'static, Vec<(RoomId, RoomKeyId)>> {
        let (listener, brought) = mpsc::unbounded();
        lock(&self.key_listeners).push(listener);
        stream::select(self.matrix.room_keys(), brought).boxed()
    }

    async fn fill_gap(&self, room: &RoomId, gap: &TimelineGap, limit: usize) -> Result<GapPage> {
        self.require_known(room)?;
        let mut page = self.pass(Call::FillGap, self.matrix.fill_gap(room, gap, limit)).await?;
        let mut mail = lock(&self.mail);
        let events = page.events.into_iter();
        page.events = events.filter_map(|event| mail.deliver(event)).collect();
        Ok(page)
    }

    async fn complete_members(&self, room: &RoomId) -> Result<Vec<Member>> {
        let list = async {
            match self.matrix.complete_members(room).await {
                Err(error) if error.kind == ErrorKind::Forbidden && self.public_lists.load(Ordering::Relaxed) => {
                    self.matrix.members(room).await
                }
                answer => answer,
            }
        };
        self.pass(Call::CompleteMembers, list).await
    }

    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>> {
        let read = self.matrix.room_account_data(room, event_type);
        self.pass(Call::ReadRecord, read).await
    }

    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        lock(&self.in_rooms).push(content.clone());
        let write = self.matrix.set_room_account_data(room, event_type, content);
        self.pass(Call::WriteRecord, write).await
    }

    async fn ignore_list(&self) -> Result<Option<BTreeSet<UserId>>> {
        self.matrix.ignore_list().await
    }

    async fn set_ignore_list(&self, users: &BTreeSet<UserId>) -> Result<()> {
        self.pass(Call::WriteIgnoreList, self.matrix.set_ignore_list(users))
            .await
    }

    async fn reserve_media(&self) -> Result<MediaUri> {
        self.pass(Call::ReserveFile, self.matrix.reserve_media()).await
    }

    async fn upload_media(&self, to: &MediaUri, media_type: &str, size: u64, bytes: MediaStream) -> Result<()> {
        let bytes = self.on_the_way(bytes);
        let upload = self.matrix.upload_media(to, media_type, size, bytes);
        self.pass(Call::UploadFile, upload).await
    }

    async fn download_media(&self, from: &MediaUri) -> Result<MediaDownload> {
        let MediaDownload { size, bytes } = self.pass(Call::DownloadFile, self.matrix.download_media(from)).await?;
        let bytes = self.on_the_way(bytes);
        Ok(MediaDownload { size, bytes })
    }

    // What needs no network.

    fn session(&self) -> Option<Session> {
        self.matrix.session()
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        let (listener, made_up) = mpsc::unbounded();
        lock(&self.listeners).push(listener);
        let (mail, hidden) = (self.mail.clone(), self.hidden.clone());
        let is_shown = move |item: &SyncItem| !room_of(item).is_some_and(|room| lock(&hidden).contains_key(room));
        let items = MatrixGateway::subscribe(self.matrix.as_ref()).filter(move |item| ready(is_shown(item)));
        let items = items.filter_map(move |item| ready(lock(&mail).on_sync(item)));
        stream::select(items, made_up).boxed()
    }

    async fn room_creator(&self, room: &RoomId) -> Result<Option<UserId>> {
        if !lock(&self.rooms).synced.contains(room) {
            return Ok(None);
        }
        let other = lock(&self.other_creator).clone();
        match other {
            Some(user) => Ok(Some(user)),
            None => self.matrix.room_creator(room).await,
        }
    }

    async fn room_creation(&self, room: &RoomId) -> Result<Option<RoomCreation>> {
        self.matrix.room_creation(room).await
    }

    async fn members(&self, room: &RoomId) -> Result<Vec<Member>> {
        if self.unreadable.load(Ordering::Relaxed) {
            return Err(UsirError::new(
                ErrorKind::Internal,
                "TEST_STORE",
                "the store cannot be read",
            ));
        }
        self.require_known(room)?;
        self.matrix.members(room).await
    }

    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()> {
        self.require_known(room)?;
        self.matrix.set_key_rule(room, rule).await
    }

    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.matrix.key_rule(room)
    }

    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        self.matrix.state(room, event_type, state_key).await
    }

    async fn state_events(&self, room: &RoomId, event_type: &str) -> Result<Vec<RoomEvent>> {
        self.require_known(room)?;
        self.matrix.state_events(room, event_type).await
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

    async fn join(&self, _: &RoomId) -> Result<()> {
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

    async fn profile_field(&self, _: &UserId, _: &str) -> Result<Option<Value>> {
        unused()
    }

    async fn set_profile_field(&self, _: &str, _: Option<Value>) -> Result<()> {
        unused()
    }
}

#[async_trait]
impl PushRules for Network {
    async fn push_rule(&self, kind: PushRuleKind, id: &str) -> Result<Option<PushRule>> {
        self.pass(Call::ReadPushRule, self.matrix.push_rule(kind, id)).await
    }

    async fn set_push_rule(&self, rule: &PushRule) -> Result<()> {
        self.pass(Call::WritePushRule, self.matrix.set_push_rule(rule)).await
    }

    async fn remove_push_rule(&self, kind: PushRuleKind, id: &str) -> Result<()> {
        self.pass(Call::RemovePushRule, self.matrix.remove_push_rule(kind, id))
            .await
    }

    async fn synced_push_rules(&self) -> Result<Option<Vec<PushRule>>> {
        self.matrix.synced_push_rules().await
    }
}

#[async_trait]
impl ServerApi for Network {
    fn address(&self) -> &ServerAddress {
        self.modules.address()
    }

    fn server_time(&self) -> Option<Timestamp> {
        let knows_time = self.knows_time.load(Ordering::Relaxed);
        self.modules.server_time().filter(|_| knows_time)
    }

    async fn declare_media(&self, declaration: &MediaDeclaration) -> Result<MediaClaim> {
        self.pass(Call::DeclareFile, self.modules.declare_media(declaration))
            .await
    }

    async fn confirm_media(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> Result<()> {
        let confirm = self.modules.confirm_media(claim_id, shown_by);
        self.pass(Call::ConfirmFile, confirm).await
    }

    async fn release_media(&self, claim_id: &str) -> Result<()> {
        self.pass(Call::ReleaseFile, self.modules.release_media(claim_id)).await
    }
}

#[async_trait]
impl IdentityProvider for Network {
    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck> {
        self.pass(Call::CheckContact, self.identity.check_contact(user)).await
    }

    async fn record_key_id(&self) -> Result<Option<String>> {
        self.identity.record_key_id().await
    }

    async fn seal(&self, ctx: &str, room: &RoomId, record: &Value) -> Result<Value> {
        self.seals.fetch_add(1, Ordering::Relaxed);
        self.check_record_key()?;
        self.identity.seal(ctx, room, record).await
    }

    async fn unseal(&self, ctx: &str, room: &RoomId, sealed: &Value) -> Result<Unsealed> {
        self.check_record_key()?;
        self.identity.unseal(ctx, room, sealed).await
    }

    async fn remember_peer_record(&self, user: &UserId, record: &RecordedIdentity) -> Result<RecordOutcome> {
        self.identity.remember_peer_record(user, record).await
    }

    async fn last_check(&self, user: &UserId) -> Result<Option<IdentityCheck>> {
        self.identity.last_check(user).await
    }

    async fn rotation_notice(&self) -> Result<Option<RotationNotice>> {
        let notice = match self.replacements() {
            0 => self.identity.rotation_notice().await?,
            _ => self.notice_of_replacements(),
        };
        lock(&self.given).extend(notice.clone());
        Ok(notice)
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        let (listener, declared) = mpsc::unbounded();
        lock(&self.identity_listeners).push(listener);
        stream::select(IdentityProvider::subscribe(self.identity.as_ref()), declared).boxed()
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

    async fn recovery_secret(&self) -> Result<RecoverySecret> {
        unused()
    }

    async fn set_up_record_key(&self, _: Option<&RecoverySecret>) -> Result<()> {
        unused()
    }

    async fn receive_record_key(&self, _: &RecoverySecret) -> Result<()> {
        unused()
    }
}

fn unused<T>() -> Result<T> {
    panic!("the engine has no use for this call yet")
}

/// The archive of one phone, on a disk that may be full, or slow.
#[derive(Default)]
pub struct Disk {
    pub archive: MemoryArchive,
    full: AtomicBool,
    slow: Mutex<Option<Gate>>,
    /// The files are on something slow.
    files_slow: Mutex<Option<Gate>>,
    /// The list of them is.
    lists_slow: Mutex<Option<Gate>>,
    /// The settings cannot be read.
    settings_lost: AtomicBool,
    /// The chats cannot be read.
    unreadable: AtomicBool,
    /// Everything that was written.
    written: Mutex<Vec<Written>>,
    /// The most that each chat let through the server at some time since
    /// [`Self::take_let_through`].
    let_through: Mutex<BTreeMap<ConversationId, Lets>>,
}

/// One transaction of a [`Disk`].
#[derive(Clone)]
enum Written {
    Commit(Vec<Mutation>),
    Import(Vec<ArchiveRow>),
}

impl Disk {
    /// A backup of the archive as it is now, without the files, on another
    /// disk.
    pub fn copy(&self) -> Self {
        let is_about_files = |mutation: &Mutation| {
            matches!(
                mutation,
                Mutation::PutFile { .. }
                    | Mutation::SetFileNote { .. }
                    | Mutation::DeleteFile { .. }
                    | Mutation::ClearFiles { .. }
            )
        };
        let copy = Self::default();
        for written in lock(&self.written).iter().cloned() {
            let again = async {
                match written {
                    Written::Commit(mut mutations) => {
                        mutations.retain(|mutation| !is_about_files(mutation));
                        copy.commit(mutations).await.map(drop)
                    }
                    Written::Import(rows) => copy.import(rows).await.map(drop),
                }
            };
            let again = again.now_or_never().expect("nothing to wait for");
            again.expect("it was written before");
        }
        copy.take_let_through();
        copy
    }

    /// The most that each chat let through the server at some time since the
    /// last call.
    pub fn take_let_through(&self) -> BTreeMap<ConversationId, Lets> {
        let chats = self.archive.conversations().now_or_never();
        let chats = chats.expect("nothing to wait for").unwrap().into_iter();
        let now = chats.map(|chat| (chat.id.clone(), Lets::of(&chat))).collect();
        std::mem::replace(&mut lock(&self.let_through), now)
    }

    /// From now on nothing can be written, or it can again.
    pub fn set_full(&self, full: bool) {
        self.full.store(full, Ordering::Relaxed);
    }

    /// What is written from now on takes until the gate opens.
    pub fn hold(&self) -> Gate {
        let gate = Gate::default();
        *lock(&self.slow) = Some(gate.clone());
        gate
    }

    /// Files that somebody opens to read from now on take until the gate
    /// opens.
    pub fn hold_files(&self) -> Gate {
        let gate = Gate::default();
        *lock(&self.files_slow) = Some(gate.clone());
        gate
    }

    /// Whoever asks from now on which files there are waits until the gate
    /// opens.
    pub fn hold_lists(&self) -> Gate {
        let gate = Gate::default();
        *lock(&self.lists_slow) = Some(gate.clone());
        gate
    }

    /// Whether the settings of the app cannot be read.
    pub fn lose_settings(&self, lost: bool) {
        self.settings_lost.store(lost, Ordering::Relaxed);
    }

    /// Whether the chats and their messages cannot be read.
    pub fn set_unreadable(&self, unreadable: bool) {
        self.unreadable.store(unreadable, Ordering::Relaxed);
    }

    fn check_readable(&self) -> Result<()> {
        match self.unreadable.load(Ordering::Relaxed) {
            true => Err(UsirError::internal("the archive cannot be read")),
            false => Ok(()),
        }
    }

    /// Something is about to be written.
    async fn begin(&self) -> Result<()> {
        if self.full.load(Ordering::Relaxed) {
            return Err(UsirError::internal("the disk is full"));
        }
        pass(&self.slow).await;
        Ok(())
    }
}

/// Waits for the gate, if there is one.
async fn pass(gate: &Mutex<Option<Gate>>) {
    let gate = lock(gate).clone();
    if let Some(gate) = gate {
        gate.pass().await;
    }
}

#[async_trait]
impl Archive for Disk {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        self.begin().await?;
        let changes = self.archive.commit(mutations.clone()).await?;
        for mutation in &mutations {
            if let Mutation::PutConversation(chat) = mutation {
                let mut let_through = lock(&self.let_through);
                let most = let_through.entry(chat.id.clone()).or_default();
                *most = Lets::of(chat).max(*most);
            }
        }
        lock(&self.written).push(Written::Commit(mutations));
        Ok(changes)
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        self.check_readable()?;
        self.archive.conversation(id).await
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        self.check_readable()?;
        self.archive.conversations().await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        self.archive.message(conversation, id).await
    }

    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        self.check_readable()?;
        self.archive.messages(conversation, window).await
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        self.archive.unread(conversation).await
    }

    async fn total_unread(&self) -> Result<u64> {
        self.archive.total_unread().await
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        if self.settings_lost.load(Ordering::Relaxed) {
            return Err(UsirError::internal("the archive cannot be read"));
        }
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

    async fn create_file(&self, size: Option<u64>) -> Result<Box<dyn FileWriter>> {
        self.archive.create_file(size).await
    }

    async fn resume_file(&self, id: &FileId) -> Result<Box<dyn FileWriter>> {
        self.archive.resume_file(id).await
    }

    async fn open_file(&self, id: &FileId) -> Result<Arc<dyn FileReader>> {
        pass(&self.files_slow).await;
        self.archive.open_file(id).await
    }

    async fn files_of(&self, conversation: &ConversationId, messages: &[MessageId]) -> Result<Vec<FileRecord>> {
        self.check_readable()?;
        pass(&self.lists_slow).await;
        self.archive.files_of(conversation, messages).await
    }

    async fn noted_files(&self, module: &str) -> Result<Vec<FileRecord>> {
        self.archive.noted_files(module).await
    }

    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        self.archive.export(after, limit).await
    }

    async fn import(&self, rows: Vec<ArchiveRow>) -> Result<Imported> {
        self.begin().await?;
        let imported = self.archive.import(rows.clone()).await?;
        lock(&self.written).push(Written::Import(rows));
        Ok(imported)
    }
}
