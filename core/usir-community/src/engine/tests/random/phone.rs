// SPDX-License-Identifier: AGPL-3.0-only

//! A phone for [`super`]. Its app gives the engine what the syncs bring and
//! has it do what is due, as the core does (`usir-core`,
//! `online/communities.rs`), and its pages read again what the engine says
//! has changed. The way to its server and its disk fail as the test says.

use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::pin::pin;
use std::sync::Mutex;

use usir_types::archive::{ArchiveChange, ConversationRecord, MessageRecord, Mutation, Window, record_kind};
use usir_types::crypto::CrossSigningReset;
use usir_types::identity::ScannedIdentity;
use usir_types::matrix::{GapPage, TimelineGap};
use usir_types::media::{InCommunity, MediaDeclaration, MediaUse};
use usir_types::server_api::CommunityFile;
use usir_types::{ConversationId, MessageId};

use super::reconciler::Reconciler;
use super::*;
use crate::events::Picture;

// -- the app while it is open -------------------------------------------------

/// The app while it is open. The system can close it at any time: here it
/// does in the middle of a request of the engine or of something that the
/// engine stores, before or after that is done.
#[derive(Default)]
pub(super) struct App(Mutex<Running>);

#[derive(Default)]
struct Running {
    /// How many of them come before the one that the app is closed at, and
    /// whether that one is done.
    end: Option<(u32, bool)>,
    is_closed: bool,
}

impl App {
    /// The system closes it after `others`, before or after the next is done.
    pub(super) fn close_after(&self, others: u32, is_done: bool) {
        self.0.lock().unwrap().end = Some((others, is_done));
    }

    /// Nobody closes it.
    fn keep_open(&self) {
        self.0.lock().unwrap().end = None;
    }

    fn open(&self) {
        self.0.lock().unwrap().is_closed = false;
    }

    fn is_closed(&self) -> bool {
        self.0.lock().unwrap().is_closed
    }

    /// Something that the engine waits for.
    async fn waits_for<T>(&self, work: impl Future<Output = T>) -> T {
        let end = {
            let mut app = self.0.lock().unwrap();
            let end = app.end.take();
            app.end = end.and_then(|(others, is_done)| Some((others.checked_sub(1)?, is_done)));
            end.filter(|(others, _)| *others == 0).map(|(_, is_done)| is_done)
        };
        if end != Some(false) {
            let done = work.await;
            if end.is_none() {
                return done;
            }
        }
        self.0.lock().unwrap().is_closed = true;
        poll_fn(|cx| {
            // Whatever else it does ends as well.
            cx.waker().wake_by_ref();
            Poll::Pending
        })
        .await
    }

    /// What it does; `None` if it is closed before that is done.
    async fn does<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut work = pin!(work);
        poll_fn(|cx| {
            if self.is_closed() {
                return Poll::Ready(None);
            }
            let done = work.as_mut().poll(cx).map(Some);
            if self.is_closed() { Poll::Ready(None) } else { done }
        })
        .await
    }
}

/// The disk of a phone, whose app can be closed while it stores something.
struct Disk {
    inner: Arc<MemoryArchive>,
    app: Arc<App>,
}

#[async_trait]
impl Archive for Disk {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        self.app.waits_for(self.inner.commit(mutations)).await
    }
    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        self.inner.conversation(id).await
    }
    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        self.inner.conversations().await
    }
    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        self.inner.message(conversation, id).await
    }
    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        self.inner.messages(conversation, window).await
    }
    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        self.inner.unread(conversation).await
    }
    async fn total_unread(&self) -> Result<u64> {
        self.inner.total_unread().await
    }
    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        self.inner.setting(key).await
    }
    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        self.inner.record(module, key).await
    }
    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        self.inner.records(module, prefix).await
    }
    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.inner.changes()
    }
}

// -- the way to the server ----------------------------------------------------

/// How a request goes wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    /// It does not reach the server.
    Lost,
    /// The server does what it is asked, and its answer gets lost.
    Unanswered,
    /// The server has had too many from this account.
    Limited,
    /// Something in front of the server is out of order.
    Unavailable,
}

/// The way from a phone to its server.
#[derive(Default)]
pub(super) struct Link {
    way: Mutex<Way>,
    pub(super) app: Arc<App>,
}

#[derive(Default)]
struct Way {
    is_down: bool,
    /// How many requests are answered before one goes wrong.
    trouble: Option<(u32, Trouble)>,
    /// How many the engine made. The syncs are the app's.
    requests: u64,
}

impl Link {
    pub(super) fn set_down(&self, is_down: bool) {
        self.way.lock().unwrap().is_down = is_down;
    }

    pub(super) fn is_down(&self) -> bool {
        self.way.lock().unwrap().is_down
    }

    /// The request after `fine` others goes wrong.
    pub(super) fn fail_after(&self, fine: u32, trouble: Trouble) {
        self.way.lock().unwrap().trouble = Some((fine, trouble));
    }

    /// Nothing goes wrong any more.
    pub(super) fn repair(&self) {
        self.app.keep_open();
        let mut way = self.way.lock().unwrap();
        way.is_down = false;
        way.trouble = None;
    }

    pub(super) fn requests(&self) -> u64 {
        self.way.lock().unwrap().requests
    }

    /// What goes wrong with the next request.
    fn next(&self) -> Option<Trouble> {
        let mut way = self.way.lock().unwrap();
        if way.is_down {
            return Some(Trouble::Lost);
        }
        let (fine, trouble) = way.trouble?;
        way.trouble = fine.checked_sub(1).map(|fine| (fine, trouble));
        (fine == 0).then_some(trouble)
    }

    /// The engine asks the server; `answer` is what it does then.
    async fn ask<T>(&self, answer: impl Future<Output = Result<T>>) -> Result<T> {
        self.way.lock().unwrap().requests += 1;
        self.app.waits_for(self.there_and_back(answer)).await
    }

    async fn there_and_back<T>(&self, answer: impl Future<Output = Result<T>>) -> Result<T> {
        let_others_go_first().await;
        match self.next() {
            None => answer.await,
            Some(Trouble::Lost) => Err(no_network()),
            Some(Trouble::Unanswered) => {
                let _ = answer.await;
                Err(no_network())
            }
            Some(Trouble::Limited) => Err(UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "HTTP 429")
                .with_retry_after_ms(LIMIT.as_millis() as u64)),
            Some(Trouble::Unavailable) => Err(UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "HTTP 502")),
        }
    }
}

/// Something else that is under way goes on.
async fn let_others_go_first() {
    let mut is_first = true;
    poll_fn(|cx| match std::mem::take(&mut is_first) {
        true => {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
        false => Poll::Ready(()),
    })
    .await;
}

/// The communities that there are, as their server has them.
#[derive(Clone, Default)]
pub(super) struct Communities(Arc<Mutex<Vec<Reconciler>>>);

impl Communities {
    pub(super) fn add(&self, community: Reconciler) {
        self.0.lock().unwrap().push(community);
    }

    /// Looks at each of them.
    pub(super) fn each<T>(&self, look: impl FnMut(&mut Reconciler) -> T) -> Vec<T> {
        self.0.lock().unwrap().iter_mut().map(look).collect()
    }

    /// Looks at the one that has `room` for its space or a channel; `None`
    /// if there is none.
    pub(super) fn of<T>(&self, room: &RoomId, look: impl FnOnce(&Reconciler) -> T) -> Option<T> {
        let communities = self.0.lock().unwrap();
        communities.iter().find(|community| community.has(room)).map(look)
    }

    /// Looks at the one with this space, also after its end.
    pub(super) fn with<T>(&self, space: &RoomId, look: impl FnOnce(&Reconciler) -> T) -> T {
        let communities = self.0.lock().unwrap();
        look(communities.iter().find(|community| community.space == *space).unwrap())
    }

    /// The events as the server has them.
    fn complete<'a>(&self, events: impl IntoIterator<Item = &'a mut RoomEvent>) {
        for event in events {
            let room = event.room_id.clone();
            self.of(&room, |community| community.complete(event));
        }
    }
}

/// The device of a phone, behind its [`Link`]. What the fake server lets
/// everybody do, a community's own looks at first.
pub(super) struct Line {
    inner: FakeMatrixClient,
    link: Arc<Link>,
    /// For what the device asks about by itself while it reads its store.
    server: FakeServer,
    communities: Communities,
    id: UserId,
    /// Whom the user of this phone let into a space: they get the keys of the
    /// messages before.
    let_in: Mutex<BTreeMap<(RoomId, UserId), LetIn>>,
}

/// Somebody whom the user of a phone let into a space.
#[derive(Clone)]
struct LetIn {
    at: Timestamp,
    /// The encryption identity that this is for. Any of these as long as the
    /// keys went to none of them, and to nobody without one.
    identities: Vec<MasterKey>,
    /// The app is still at it, and gets to who they are at any time.
    is_under_way: bool,
}

impl LetIn {
    /// The keys go to them by `identity`. Whether that is who was let in.
    fn goes_to(&mut self, identity: &MasterKey) -> bool {
        let is_right = self.identities.contains(identity);
        self.identities = vec![identity.clone()];
        self.is_under_way = false;
        is_right
    }
}

impl Line {
    /// The user of this phone starts to let somebody in, who goes by
    /// `identity`, or is one that the app has to ask about first.
    fn lets_in(&self, space: &RoomId, user: &UserId, now: Timestamp, identity: Option<MasterKey>) {
        let mut let_in = self.let_in.lock().unwrap();
        let whom = (space.clone(), user.clone());
        if identity.is_some() || !let_in.contains_key(&whom) {
            let is_under_way = identity.is_some();
            let identities = identity.into_iter().collect();
            let new = LetIn {
                at: now,
                identities,
                is_under_way,
            };
            let_in.insert(whom, new);
        }
    }

    /// Whatever came of it.
    fn has_let_in(&self, space: &RoomId, user: &UserId) {
        if let Some(it) = self.let_in.lock().unwrap().get_mut(&(space.clone(), user.clone())) {
            it.is_under_way = false;
        }
    }

    /// The phone has heard of an event.
    fn hears_of(&self, event: &RoomEvent) {
        let is_out = event.event_type == "m.room.member"
            && matches!(event.content["membership"].as_str(), Some("leave" | "ban"));
        let Some(user) = event.state_key.as_deref().filter(|_| is_out) else {
            return;
        };
        let whom = (event.room_id.clone(), UserId::new(user));
        let mut let_in = self.let_in.lock().unwrap();
        if let_in.get(&whom).is_some_and(|it| it.at < event.origin_server_ts) {
            let_in.remove(&whom);
        }
    }

    /// What the device has stored. Now and then it asks the server on the
    /// way, while there is one.
    async fn read<T>(&self, stored: impl Future<Output = T>) -> T {
        let mut stored = pin!(stored);
        poll_fn(|cx| {
            self.server.set_reachable(!self.link.is_down());
            let read = stored.as_mut().poll(cx);
            self.server.set_reachable(true);
            read
        })
        .await
    }

    fn lets_invite(&self, room: &RoomId) -> Result<()> {
        let answer = self.communities.of(room, |c| c.lets_invite(&self.id, room));
        answer.unwrap_or(Ok(()))
    }
}

#[async_trait]
impl MatrixGateway for Line {
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> Result<Session> {
        self.inner.login_with_token(token, device_id).await
    }
    async fn restore_session(&self, session: Session) -> Result<()> {
        self.inner.restore_session(session).await
    }
    fn session(&self) -> Option<Session> {
        self.inner.session()
    }
    /// One that gets no answer is asked for again, and brings the same.
    async fn sync_once(&self, timeout: Duration) -> Result<Vec<SyncItem>> {
        self.link.there_and_back(std::future::ready(Ok(()))).await?;
        let mut items = self.inner.sync_once(timeout).await?;
        let events = items.iter_mut().filter_map(|item| match item {
            SyncItem::State(event) | SyncItem::Timeline(event) => Some(event),
            _ => None,
        });
        self.communities.complete(events);
        Ok(items)
    }
    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.inner.subscribe()
    }
    fn position(&self) -> SyncPosition {
        self.inner.position()
    }
    async fn taken(&self, position: SyncPosition) -> Result<()> {
        self.inner.taken(position).await
    }
    async fn create_room(&self, request: CreateRoom) -> Result<RoomId> {
        self.link.ask(self.inner.create_room(request)).await
    }
    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let answer = async {
            self.lets_invite(room)?;
            self.inner.invite(room, user).await
        };
        self.link.ask(answer).await
    }
    async fn invite_with_history(
        &self,
        room: &RoomId,
        user: &UserId,
        since: Timestamp,
        signed_by: Option<&MasterKey>,
    ) -> Result<()> {
        // The server deletes the rooms of a community that is closed for good.
        let space = self.communities.of(room, |c| c.space.clone());
        let let_in = || {
            let whom = (space.clone()?, user.clone());
            Some((self.let_in.lock().unwrap(), whom))
        };
        if let Some((let_in, whom)) = let_in() {
            assert!(
                let_in.contains_key(&whom),
                "{} hands the messages of {room} to {user}",
                self.id
            );
        }
        let answer = async {
            self.lets_invite(room)?;
            self.inner.invite_with_history(room, user, since, signed_by).await?;
            if let Some((mut let_in, whom)) = let_in() {
                let identity = signed_by.expect("somebody vouches for the devices");
                let it = let_in.get_mut(&whom).expect("they were let in");
                assert!(
                    it.goes_to(identity),
                    "{} hands the messages of {room} to somebody else than {user}",
                    self.id
                );
            }
            Ok(())
        };
        self.link.ask(answer).await
    }
    async fn join(&self, room: &RoomId) -> Result<()> {
        self.link.ask(self.inner.join(room)).await
    }
    async fn leave(&self, room: &RoomId) -> Result<()> {
        let answer = async {
            let let_go = self.communities.of(room, |c| c.lets_leave(&self.id, room));
            let_go.unwrap_or(Ok(()))?;
            self.inner.leave(room).await
        };
        self.link.ask(answer).await
    }
    async fn join_via(&self, room: &RoomId, via: &[String]) -> Result<()> {
        self.link.ask(self.inner.join_via(room, via)).await
    }
    async fn knock(&self, room: &RoomId, via: &[String], reason: Option<&str>) -> Result<()> {
        self.link.ask(self.inner.knock(room, via, reason)).await
    }
    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.link.ask(self.inner.kick(room, user, reason)).await
    }
    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.link.ask(self.inner.ban(room, user, reason)).await
    }
    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.link.ask(self.inner.unban(room, user, reason)).await
    }
    async fn event(&self, room: &RoomId, event: &EventId) -> Result<RoomEvent> {
        let mut event = self.link.ask(self.inner.event(room, event)).await?;
        self.communities.complete([&mut event]);
        Ok(event)
    }
    async fn fill_gap(&self, room: &RoomId, gap: &TimelineGap, limit: usize) -> Result<GapPage> {
        let mut page = self.link.ask(self.inner.fill_gap(room, gap, limit)).await?;
        self.communities.complete(&mut page.events);
        Ok(page)
    }
    /// The device has what a sync brought it as a server sent it.
    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        let mut content = self.read(self.inner.state(room, event_type, state_key)).await?;
        if let Some(content) = content.as_mut().filter(|_| event_type == "m.room.member") {
            let events = self.read(self.inner.state_events(room, event_type)).await;
            let mut events = events.unwrap_or_default();
            events.retain(|event| event.state_key.as_deref() == Some(state_key) && event.content == *content);
            self.communities.complete(&mut events);
            if let Some(event) = events.pop() {
                *content = event.content;
            }
        }
        Ok(content)
    }
    async fn room_state(&self, room: &RoomId) -> Result<Vec<RoomEvent>> {
        let mut state = self.link.ask(self.inner.room_state(room)).await?;
        self.communities.complete(&mut state);
        Ok(state)
    }
    async fn state_events(&self, room: &RoomId, event_type: &str) -> Result<Vec<RoomEvent>> {
        let mut events = self.read(self.inner.state_events(room, event_type)).await?;
        self.communities.complete(&mut events);
        Ok(events)
    }
    async fn room_creator(&self, room: &RoomId) -> Result<Option<UserId>> {
        self.inner.room_creator(room).await
    }
    async fn room_creation(&self, room: &RoomId) -> Result<Option<RoomCreation>> {
        self.inner.room_creation(room).await
    }
    async fn members(&self, room: &RoomId) -> Result<Vec<RoomMember>> {
        self.read(self.inner.members(room)).await
    }
    async fn complete_members(&self, room: &RoomId) -> Result<Vec<RoomMember>> {
        self.link.ask(self.inner.complete_members(room)).await
    }
    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()> {
        // Messages to everybody, in what never was open to everybody.
        let was_encrypted = self.communities.of(room, |c| c.was_created_encrypted(room));
        let opens = rule == KeyRule::Unencrypted && was_encrypted == Some(true);
        assert!(!opens, "{} sends messages unencrypted in {room}", self.id);
        self.inner.set_key_rule(room, rule).await
    }
    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.inner.key_rule(room)
    }
    async fn send_state(&self, room: &RoomId, event: StateEvent) -> Result<EventId> {
        let answer = async {
            let admitted = self.communities.of(room, |c| c.admits(&self.id, room, &event));
            admitted.unwrap_or(Ok(()))?;
            self.inner.send_state(room, event).await
        };
        self.link.ask(answer).await
    }
    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId> {
        self.link.ask(self.inner.send_message(room, event_type, content)).await
    }
    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        self.link.ask(self.inner.devices(user)).await
    }
    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<ToDeviceReport> {
        let answer = self.inner.send_to_device(event_type, targets, signed_by, content);
        self.link.ask(answer).await
    }
    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>> {
        self.link.ask(self.inner.room_account_data(room, event_type)).await
    }
    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        let answer = self.inner.set_room_account_data(room, event_type, content);
        self.link.ask(answer).await
    }
    async fn set_own_room_profile(&self, room: &RoomId, profile: &RoomProfile) -> Result<()> {
        self.link.ask(self.inner.set_own_room_profile(room, profile)).await
    }
    async fn profile_field(&self, user: &UserId, field: &str) -> Result<Option<Value>> {
        self.link.ask(self.inner.profile_field(user, field)).await
    }
    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> Result<()> {
        self.link.ask(self.inner.set_profile_field(field, value)).await
    }
}

/// The modules of the server, behind the [`Link`] of a phone. For a community
/// "on another server" they ask the one that has it.
struct Services {
    inner: Modules,
    /// The same without the script: it looks after the files itself.
    files: Arc<FakeServerApi>,
    link: Arc<Link>,
    communities: Communities,
}

#[async_trait]
impl ServerApi for Services {
    fn address(&self) -> &ServerAddress {
        self.inner.address()
    }

    fn server_time(&self) -> Option<Timestamp> {
        self.inner.server_time()
    }

    async fn create_community(&self, new: &NewCommunity, request_id: &str) -> Result<CommunityRef> {
        self.link.ask(self.inner.create_community(new, request_id)).await
    }

    async fn preview_community(&self, community: &CommunityRef) -> Result<CommunityPreview> {
        let there = match self.communities.with(&community.space_id, Reconciler::is_over) {
            // It goes on to say so when the rooms are gone.
            true => dissolved_long_ago(),
            false => CommunityRef {
                server_name: SERVER.to_owned(),
                space_id: community.space_id.clone(),
            },
        };
        self.link.ask(self.inner.preview_community(&there)).await
    }

    async fn community_media(&self, community: &CommunityRef, cursor: Option<&str>) -> Result<CommunityMedia> {
        self.link.ask(self.files.community_media(community, cursor)).await
    }

    async fn confirm_media(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> Result<()> {
        self.link.ask(self.files.confirm_media(claim_id, shown_by)).await
    }

    async fn release_media(&self, claim_id: &str) -> Result<()> {
        self.link.ask(self.files.release_media(claim_id)).await
    }

    async fn server_reachability(&self, server_name: &str) -> Result<Reachability> {
        self.link.ask(self.inner.server_reachability(server_name)).await
    }
}

/// A community of which every server knows that it is over.
pub(super) fn dissolved_long_ago() -> CommunityRef {
    CommunityRef {
        server_name: ELSEWHERE.to_owned(),
        space_id: RoomId::new(format!("!{}", "0".repeat(43))),
    }
}

// -- the app --------------------------------------------------------------------

/// What the app shows of a community.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Page {
    pub(super) view: CommunityView,
    pub(super) members: Vec<MemberEntry>,
    pub(super) applications: Vec<Application>,
    pub(super) waiting: Vec<WaitingMember>,
    pub(super) banned: Vec<BannedAccount>,
    pub(super) sent: Vec<SentReport>,
    pub(super) received: Vec<ReceivedReport>,
}

impl Page {
    pub(super) fn of(engine: &Engine, space: &RoomId) -> Option<Self> {
        Some(Self {
            view: engine.view(space)?,
            members: engine.members(space)?,
            applications: engine.applications(space)?,
            waiting: engine.waiting(space)?,
            banned: engine.banned(space)?,
            sent: engine.sent_reports(space),
            received: engine.received_reports(space),
        })
    }
}

/// What a sync brought.
#[derive(Clone)]
enum Brought {
    Item(Box<SyncItem>),
    /// That was all of it: the next one goes on from here.
    End(SyncPosition),
}

/// A phone with the app. See the module documentation.
pub(super) struct Phone {
    pub(super) id: UserId,
    pub(super) link: Arc<Link>,
    pub(super) client: Arc<Line>,
    pub(super) engine: Engine,
    pub(super) archive: Arc<MemoryArchive>,
    /// What the last backup has of it.
    pub(super) backup: RefCell<Vec<Mutation>>,
    identity: Arc<FakeIdentity>,
    contacts: Arc<Contacts>,
    /// What the server has of the files of the account.
    files: Arc<FakeServerApi>,
    clock: Arc<ManualClock>,
    /// What the engine has not had yet.
    queue: RefCell<VecDeque<Brought>>,
    /// What the app shows, by space.
    pub(super) pages: RefCell<BTreeMap<RoomId, Page>>,
    /// It took the place of another one.
    pub(super) is_new: bool,
    /// The spaces that the account was in or applied to, as the app showed
    /// it: these stay until the user takes them off.
    pub(super) known: RefCell<BTreeSet<RoomId>>,
    /// The encryption identities of others that the user has confirmed or
    /// seen on their phones, the last ones.
    trusted: RefCell<BTreeMap<UserId, MasterKey>>,
    /// The engine rests until then, whatever is due.
    not_before: Cell<Timestamp>,
    /// The app gives the engine one thing after the other.
    hears: OpLock<()>,
    /// And has it do what is due once at a time.
    ticks: OpLock<()>,
}

impl Phone {
    /// A phone on which `name` logs in for the first time. The identity comes
    /// from `old`, the phone before it, which is logged out, unless it `is_lost`:
    /// then they [`make another`](Self::makes_an_identity). So does what the
    /// last backup has if the user `restores` it.
    pub(super) async fn new(world: &World, name: &str, old: Option<&Self>, restores: bool, is_lost: bool) -> Self {
        let client = world.server.logged_in_client(name).await;
        if let Some(old) = old {
            if !is_lost {
                let keys = old.client.inner.export_private_keys().await.unwrap();
                client.import_private_keys(&keys).await.unwrap();
            }
            old.client.inner.log_out().await.unwrap();
        }
        client.bootstrap_cross_signing().await.unwrap();
        let identity = FakeIdentity::new(
            &world.identities,
            Arc::new(client.clone()),
            world.clock.clone(),
            Arc::new(SeededRng::new(8)),
        );
        let contacts = Contacts::new(&identity);
        let archive = Arc::new(MemoryArchive::new());
        let backup = old.map(|old| old.backup.borrow().clone()).unwrap_or_default();
        if restores {
            archive.commit(backup.clone()).await.unwrap();
            // The direct chats are in it as well.
            let registered = old.map(|old| old.contacts.registered.lock().unwrap().clone());
            *contacts.registered.lock().unwrap() = registered.unwrap_or_default();
        }
        Self {
            is_new: old.is_some(),
            backup: RefCell::new(backup),
            ..Self::with(world, client, Arc::new(identity), contacts, archive, Arc::default())
        }
    }

    /// What matters only on one phone is not in a backup.
    pub(super) async fn back_up(&self) {
        let records = self.archive.records(ARCHIVE_MODULE, "").await.unwrap();
        let carried = |key: &str| record_kind(ARCHIVE_MODULE, key).unwrap().carried;
        let records = records.into_iter().filter(|(key, _)| carried(key));
        let records = records.map(|(key, value)| Mutation::SetRecord {
            module: ARCHIVE_MODULE.to_owned(),
            key,
            value: Some(value),
        });
        *self.backup.borrow_mut() = records.collect();
    }

    fn with(
        world: &World,
        client: FakeMatrixClient,
        identity: Arc<FakeIdentity>,
        contacts: Arc<Contacts>,
        archive: Arc<MemoryArchive>,
        link: Arc<Link>,
    ) -> Self {
        let session = client.session().unwrap();
        let id = session.user_id;
        let files = Arc::new(world.modules.api(Some(&session.access_token)));
        let modules = Modules {
            inner: world.modules.api(Some(&session.access_token)),
            script: world.script.clone(),
            id: id.clone(),
            service: world.service.clone(),
            clock: world.clock.clone(),
        };
        let client = Arc::new(Line {
            inner: client,
            link: link.clone(),
            server: world.modules.clone(),
            communities: world.communities.clone(),
            id: id.clone(),
            let_in: Mutex::default(),
        });
        let disk = Disk {
            inner: archive.clone(),
            app: link.app.clone(),
        };
        let parts = Parts {
            matrix: client.clone(),
            server: Arc::new(Services {
                inner: modules,
                files: files.clone(),
                link: link.clone(),
                communities: world.communities.clone(),
            }),
            identity: identity.clone(),
            contacts: contacts.clone(),
            archive: Arc::new(disk),
            clock: world.clock.clone(),
            rng: Arc::new(SeededRng::new(7)),
        };
        Self {
            engine: Engine::new(parts, id.clone()),
            id,
            link,
            client,
            archive,
            backup: RefCell::default(),
            identity,
            contacts,
            files,
            clock: world.clock.clone(),
            queue: RefCell::default(),
            pages: RefCell::default(),
            is_new: false,
            known: RefCell::default(),
            trusted: RefCell::default(),
            not_before: Cell::new(Timestamp::UNIX_EPOCH),
            hears: OpLock::new(()),
            ticks: OpLock::new(()),
        }
    }

    /// The same phone after the app was closed. What the engine did not get
    /// to comes again.
    pub(super) async fn restarted(&self, world: &World) -> Self {
        let client = world.server.client();
        client.restore_session(self.client.session().unwrap()).await.unwrap();
        self.link.app.open();
        let phone = Self::with(
            world,
            client,
            self.identity.clone(),
            self.contacts.clone(),
            self.archive.clone(),
            self.link.clone(),
        );
        *phone.client.let_in.lock().unwrap() = self.client.let_in.lock().unwrap().clone();
        Self {
            is_new: self.is_new,
            backup: RefCell::new(self.backup.take()),
            known: RefCell::new(self.known.take()),
            trusted: RefCell::new(self.trusted.take()),
            ..phone
        }
    }

    /// The system has closed the app.
    pub(super) fn is_closed(&self) -> bool {
        self.link.app.is_closed()
    }

    /// The encryption identity of the account.
    pub(super) async fn identity(&self) -> MasterKey {
        let own = self.client.inner.own_cross_signing().await.unwrap();
        own.master_key.expect("everybody has set one up")
    }

    /// The account gets another encryption identity, which this phone makes.
    pub(super) async fn makes_an_identity(&self, server: &FakeMatrix) -> MasterKey {
        let client = &self.client.inner;
        let made = client.start_cross_signing_reset().await.unwrap();
        let asked = client.submit_cross_signing_reset().await.unwrap();
        let CrossSigningReset::NeedsReauth { uia_session } = asked else {
            panic!("the account has one");
        };
        let credential = server.reauth_credential(&self.id, &uia_session).unwrap();
        client.finish_cross_signing_reset(&credential).await.unwrap();
        made
    }

    /// Whether `user` goes by another `identity` than the one that the user
    /// of this phone has confirmed or seen last, or a direct chat has.
    pub(super) fn doubts(&self, user: &UserId, identity: &MasterKey) -> bool {
        if let Some(trusted) = self.trusted.borrow().get(user) {
            return trusted != identity;
        }
        self.contacts.take_in();
        let chat = self.contacts.registered.lock().unwrap().get(user).cloned();
        chat.is_some_and(|chat| chat != Registered::Key(identity.clone()))
    }

    /// Whether the user can let somebody into `space` without a question of
    /// the app, if they go by `identity`.
    fn is_no_question(&self, space: &RoomId, user: &UserId, identity: &MasterKey) -> bool {
        // Whose invitations are still going out was somebody then.
        let is_same = || {
            self.engine
                .sees_through(space, user)
                .is_none_or(|before| before == *identity)
        };
        !self.doubts(user, identity) && (self.trusted.borrow().contains_key(user) || is_same())
    }

    /// Whether the app has yet to send `user` invitations into `space`.
    pub(super) fn sees_to(&self, space: &RoomId, user: &UserId) -> bool {
        self.engine.sees_through(space, user).is_some()
    }

    /// The user lets somebody in, who goes by `identity` if they have one:
    /// `work` is what the app does.
    pub(super) async fn lets_in<T>(
        &self,
        space: &RoomId,
        user: &UserId,
        identity: Option<MasterKey>,
        work: impl Future<Output = Result<T>>,
    ) {
        let identity = identity.filter(|identity| self.is_no_question(space, user, identity));
        self.client.lets_in(space, user, self.clock.now(), identity);
        self.does(work).await;
        self.client.has_let_in(space, user);
    }

    /// `user` goes by another `identity` from now on.
    pub(super) fn may_take(&self, user: &UserId, identity: &MasterKey) {
        let mut let_in = self.client.let_in.lock().unwrap();
        for ((space, _), it) in let_in.iter_mut().filter(|((_, whom), _)| whom == user) {
            if it.is_under_way && self.is_no_question(space, user, identity) {
                it.identities.push(identity.clone());
            }
        }
    }

    /// The user has a direct chat with `user` since they go by `identity`.
    pub(super) fn chats_with(&self, user: &UserId, identity: MasterKey) {
        self.contacts.say(user, Registered::Key(identity));
    }

    /// The user confirms who `user` is, whom the app asked about. `identity`
    /// is what they go by.
    pub(super) async fn confirms(&self, user: &UserId, identity: MasterKey) {
        if self.does(self.engine.confirm_identity(user)).await.is_some() {
            self.trusts(user, identity);
        }
    }

    /// The user scans the code on the phone of `user`, which shows
    /// `identity`.
    pub(super) async fn meets(&self, user: &UserId, identity: MasterKey) {
        let scanned = ScannedIdentity {
            master_key: identity.clone(),
            current_key: None,
        };
        self.identity.verify_in_person(user, &scanned).await.unwrap();
        self.trusts(user, identity);
    }

    fn trusts(&self, user: &UserId, identity: MasterKey) {
        let mut let_in = self.client.let_in.lock().unwrap();
        for (_, it) in let_in.iter_mut().filter(|((_, whom), _)| whom == user) {
            it.identities = vec![identity.clone()];
        }
        self.trusted.borrow_mut().insert(user.clone(), identity);
    }

    /// Whom the app has asked about.
    pub(super) fn asks_about(&self) -> Vec<UserId> {
        self.engine.lock().asked.keys().cloned().collect()
    }

    /// What the user has the app do. `None` if the app is closed meanwhile or
    /// it does not work, which they see, and try again or not. But nothing is
    /// to go wrong inside the engine.
    pub(super) async fn does<T>(&self, work: impl Future<Output = Result<T>>) -> Option<T> {
        match self.link.app.does(work).await? {
            Ok(done) => Some(done),
            Err(e) => {
                assert!(e.kind != ErrorKind::Internal || is_of_the_disk(&e), "{e:?}");
                None
            }
        }
    }

    /// The app uploads a picture that the user has chosen for the community,
    /// or for how they show there. `None` if that does not work.
    pub(super) async fn uploads(&self, community: &CommunityRef, shown: InCommunity) -> Option<Picture> {
        if self.link.is_down() {
            return None;
        }
        let picture = b"picture";
        let uri = self.client.inner.reserve_media().await.ok()?;
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            used_for: MediaUse::Community(community.clone(), shown),
            size: picture.len() as u64,
            media_type: None,
        };
        let claim = self.files.declare_media(&declaration).await.ok()?;
        let file = futures::stream::iter([Ok(picture.to_vec())]).boxed();
        let upload = self
            .client
            .inner
            .upload_media(&uri, "image/png", declaration.size, file);
        upload.await.unwrap();
        Some(Picture {
            uri,
            claim_id: claim.id,
        })
    }

    /// The pictures that the server keeps for a community of which this is
    /// the phone of the owner or of an admin.
    pub(super) async fn kept_pictures(&self, community: &CommunityRef) -> Vec<CommunityFile> {
        let (mut files, mut cursor) = (Vec::new(), None);
        loop {
            let page = self.files.community_media(community, cursor.as_deref()).await.unwrap();
            files.extend(page.files);
            cursor = page.next_cursor;
            if cursor.is_none() {
                return files;
            }
        }
    }

    /// Whether the account data of `space` knows the picture with this claim:
    /// the one that the account has there, or one that it had.
    pub(super) async fn has_had(&self, space: &RoomId, claim_id: &str) -> bool {
        let content = self.client.inner.room_account_data(space, events::PROFILE).await;
        let content = content.unwrap().unwrap_or_default();
        let all = events::former_profiles(&content).into_iter().chain([content]);
        let mut pictures = all.filter_map(|profile| events::parse_own_picture(&profile));
        pictures.any(|picture| picture.claim_id == claim_id)
    }

    /// The engine reads the archive, before anything else. It tries again
    /// after a while if that fails.
    pub(super) async fn start(&self) {
        while let Some(started) = self.link.app.does(self.engine.start()).await {
            match started {
                Ok(updates) => return self.show(&updates),
                Err(e) => assert!(is_of_the_disk(&e), "start: {e:?}"),
            }
            self.clock.sleep(Duration::from_secs(10)).await;
        }
    }

    /// The engine reads who is in one more of the communities. Tells whether
    /// there was one.
    pub(super) async fn recall(&self) -> bool {
        let read = self.link.app.does(self.engine.recall()).await.flatten();
        let goes_on = read.is_some();
        self.show(&read.unwrap_or_default());
        goes_on
    }

    /// Asks the server for what is new.
    pub(super) async fn fetch(&self) {
        let _turn = self.hears.lock().await;
        // Without an answer the app asks again later.
        let Some(Ok(mut items)) = self.link.app.does(self.client.sync_once(Duration::ZERO)).await else {
            return;
        };
        if !items.is_empty() {
            sort_by_room(&mut items, &self.id);
            let mut queue = self.queue.borrow_mut();
            queue.extend(items.into_iter().map(|item| Brought::Item(Box::new(item))));
            queue.push_back(Brought::End(self.client.position()));
        }
    }

    /// How much the engine has not had yet.
    pub(super) fn waiting(&self) -> usize {
        if self.is_closed() { 0 } else { self.queue.borrow().len() }
    }

    /// The engine gets all that is new. Tells whether anything was.
    pub(super) async fn catch_up(&self) -> bool {
        self.fetch().await;
        let is_behind = self.waiting() > 0;
        while self.waiting() > 0 {
            self.handle().await;
        }
        is_behind
    }

    /// Gives the engine the next of what the syncs brought, again if it does
    /// not take it because of the disk.
    pub(super) async fn handle(&self) {
        let _turn = self.hears.lock().await;
        let next = self.queue.borrow().front().cloned().filter(|_| !self.is_closed());
        match next {
            None => return,
            Some(Brought::End(position)) => self.client.taken(position).await.unwrap(),
            Some(Brought::Item(item)) => loop {
                let Some(done) = self.link.app.does(self.engine.handle(&item)).await else {
                    return;
                };
                match done {
                    Ok(updates) => {
                        if let SyncItem::State(event) | SyncItem::Timeline(event) = &*item {
                            self.client.hears_of(event);
                        }
                        break self.show(&updates);
                    }
                    Err(e) => assert!(is_of_the_disk(&e), "{} fails at {item:?}: {e:?}", self.id),
                }
                self.clock.sleep(Duration::from_secs(1)).await;
            },
        }
        self.queue.borrow_mut().pop_front();
    }

    /// When the app has the engine do what is due next, which it does only
    /// with a network, and not all the time.
    pub(super) fn due_at(&self) -> Option<Timestamp> {
        let is_able = !self.link.is_down() && !self.is_closed();
        let due = self.engine.next_deadline().filter(|_| is_able);
        due.map(|due| due.max(self.not_before.get()))
    }

    /// The engine does what is due. Tells whether anything was.
    pub(super) async fn tick(&self) -> bool {
        let _turn = self.ticks.lock().await;
        if self.due_at().is_none_or(|at| at > self.clock.now()) {
            return false;
        }
        let Some(done) = self.link.app.does(self.engine.tick()).await else {
            return true;
        };
        let pause = match done {
            Ok(updates) => {
                self.show(&updates);
                Duration::from_secs(1)
            }
            Err(e) => {
                assert!(e.kind != ErrorKind::Internal || is_of_the_disk(&e), "tick: {e:?}");
                Duration::from_secs(60)
            }
        };
        self.not_before.set(self.clock.now().saturating_add(pause));
        true
    }

    /// Whether it has heard who created the community. It has not when more
    /// happened before it got to what came along with an application.
    pub(super) fn knows_the_operator(&self, space: &RoomId) -> bool {
        let inner = self.engine.lock();
        let community = inner.followed.get(space).map(|f| &f.space);
        community.is_some_and(|space| space.service.is_some() || space.creator.is_some())
    }

    /// The pages read again what changed.
    pub(super) fn show(&self, updates: &[Update]) {
        let mut pages = self.pages.borrow_mut();
        for update in updates {
            match update {
                Update::Changed(space) => {
                    pages.remove(space);
                    let Some(page) = Page::of(&self.engine, space) else {
                        continue;
                    };
                    if matches!(page.view.state, CommunityState::Member | CommunityState::Applied) {
                        self.known.borrow_mut().insert(space.clone());
                    }
                    pages.insert(space.clone(), page);
                }
                Update::Reports(space) => {
                    if let Some(page) = pages.get_mut(space) {
                        page.sent = self.engine.sent_reports(space);
                        page.received = self.engine.received_reports(space);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Whether the disk is why the engine could not do something.
pub(super) fn is_of_the_disk(error: &UsirError) -> bool {
    error.message.starts_with("archive: ")
}
