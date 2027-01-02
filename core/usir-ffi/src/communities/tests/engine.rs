// SPDX-License-Identifier: AGPL-3.0-only

//! What the app hears of the communities of the account, and has the engine
//! do with them.

mod files;
mod forget;
mod notices;
mod operators;
mod pictures;
mod pinned;
mod reports;
mod unread;

use std::future::ready;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::BoxStream;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use usir_community::events::{SETTINGS, STATUS};
use usir_core::SystemClock;
use usir_core::online::{Connection, Modules};
use usir_testkit::matrix::FakeMatrixClient;
use usir_testkit::server_api::file_of;
use usir_types::Clock;
use usir_types::archive::{Doubt, Marks, MessageRecord, Mutation};
use usir_types::clock::timeout;
use usir_types::error::codes::{M_FORBIDDEN, NOT_FOUND};
use usir_types::matrix::{MatrixGateway, RoomEvent, StateEvent};
use usir_types::{Archive, ConversationId, EventId};

use super::*;
use crate::api::app::NetworkKind;
use crate::api::communities::{CommunityListDiff, NewCommunity};
use crate::api::community::{
    ApplicationListDiff, BannedAccount, BannedListDiff, ChangeEffect, ChannelAccess, ChannelKind, Community,
    CommunityAction, CommunityChange, CommunityClosing, CommunityHint, CommunityRole, CommunityState, CommunityView,
    FileUploaders, GroupFileListDiff, InviteBatch, JoinApplication, JoinMode, ListingRefusal, ListingRemoval,
    ListingState, ListingStatus, MemberAction, MemberEntry, MemberFileUsage, MemberListDiff, WaitingListDiff,
    WaitingMember,
};
use crate::api::conversation::{MessageContent, MessageView};
use crate::api::reports::{ReceivedReport, ReceivedReportListDiff, ReportReason};

const CHANNELS: [&str; 3] = ["announcements", "files", "general"];

/// What the app hears from a stream of C1, to which it listens all the time.
struct Heard<T>(mpsc::UnboundedReceiver<T>);

impl<T: Send + 'static> Heard<T> {
    fn of(stream: BoxStream<'static, T>) -> Self {
        let (to, heard) = mpsc::unbounded_channel();
        tokio::spawn(stream.map(move |item| to.send(item).is_ok()).all(ready));
        Self(heard)
    }

    /// The next one; `None` when there is none any more.
    async fn next(&mut self) -> Option<T> {
        let next = timeout(&SystemClock, Duration::from_secs(10), self.0.recv()).await;
        next.expect("nothing comes")
    }

    async fn until(&mut self, so: impl Fn(&T) -> bool) -> T {
        loop {
            let item = self.next().await.expect("it goes on");
            if so(&item) {
                return item;
            }
        }
    }

    /// The last one of those that have come by now, if there is a new one.
    fn now(&mut self) -> Option<T> {
        std::iter::from_fn(|| self.0.try_recv().ok()).last()
    }
}

/// A change of a list, as the app makes it.
trait Diff: Send + 'static {
    type Item;

    fn make(self, items: &mut Vec<Self::Item>);
}

macro_rules! diffs {
    ($($diff:ident: $item:ident),+ $(,)?) => {$(
        impl Diff for $diff {
            type Item = $item;

            fn make(self, items: &mut Vec<$item>) {
                match self {
                    Self::Reset { items: all } => *items = all,
                    Self::Insert { index, item } => items.insert(index as usize, item),
                    Self::Update { index, item } => items[index as usize] = item,
                    Self::Remove { index } => drop(items.remove(index as usize)),
                }
            }
        }
    )+};
}

diffs! {
    CommunityListDiff: CommunityView,
    MemberListDiff: MemberEntry,
    ApplicationListDiff: JoinApplication,
    WaitingListDiff: WaitingMember,
    BannedListDiff: BannedAccount,
    GroupFileListDiff: MessageView,
    ReceivedReportListDiff: ReceivedReport,
}

/// A list as the app shows it.
struct List<D: Diff> {
    changes: Heard<Vec<D>>,
    items: Vec<D::Item>,
}

impl<D: Diff> List<D> {
    /// The list as it is when the app opens it.
    async fn of(stream: BoxStream<'static, Vec<D>>) -> Self {
        let mut list = Self {
            changes: Heard::of(stream),
            items: Vec::new(),
        };
        let first = list.changes.next().await;
        list.take(first.expect("it goes on"));
        list
    }

    fn take(&mut self, changes: Vec<D>) {
        for change in changes {
            change.make(&mut self.items);
        }
    }

    /// The list with everything that the app has heard by now.
    fn now(&mut self) -> &[D::Item] {
        while let Ok(changes) = self.changes.0.try_recv() {
            self.take(changes);
        }
        &self.items
    }

    async fn until(&mut self, so: impl Fn(&[D::Item]) -> bool) -> &[D::Item] {
        while !so(&self.items) {
            let changes = self.changes.next().await;
            self.take(changes.expect("it goes on"));
        }
        &self.items
    }
}

/// An app with somebody logged in.
struct App {
    phone: Phone,
    user: String,
    api: CommunitiesApi,
}

impl App {
    async fn of(world: &World, name: &str) -> Self {
        let phone = world.phone().await;
        let (_, user) = phone.log_in(world, &format!("{name}@mail.test")).await;
        let app = Self {
            api: CommunitiesApi::new(phone.core.clone()),
            user: user.unwrap(),
            phone,
        };
        // As the app does when somebody logs in for the first time.
        let login = app.phone.core.account.state().login.unwrap();
        login.device.crypto.bootstrap_cross_signing().await.unwrap();
        app
    }

    async fn creates(&self, name: &str, join_mode: JoinMode) -> String {
        let new = NewCommunity {
            name: name.to_owned(),
            description: Some("每周一本".to_owned()),
            join_mode,
            retention_days: Some(30),
        };
        self.api.create_community(new).await.unwrap()
    }

    async fn opens(&self, id: &str) -> Community {
        self.api.open_community(id.to_owned()).await.unwrap()
    }

    async fn communities(&self) -> List<CommunityListDiff> {
        List::of(list(&self.phone.core)).await
    }

    /// One of them, as a list shows it that opens now.
    async fn shows(&self, id: &str) -> CommunityView {
        let all = self.communities().await.items;
        let view = all.into_iter().find(|view| view.community_id == id);
        view.expect("it is in the list")
    }

    /// Waits until the community shows like that.
    async fn sees(&self, id: &str, so: impl Fn(&CommunityView) -> bool) -> CommunityView {
        let community = named(id).unwrap();
        let mut views = Heard::of(live::one(&self.phone.core, &community));
        let view = views.until(|view| view.as_ref().is_some_and(&so)).await;
        view.unwrap()
    }

    async fn is(&self, id: &str, state: CommunityState) -> CommunityView {
        self.sees(id, |view| view.state == state).await
    }

    /// Waits until the account is in the channels of the community as well.
    async fn is_in(&self, id: &str) -> CommunityView {
        let joined = |channel: &community::ChannelView| matches!(channel.access, ChannelAccess::Joined { .. });
        let all = |view: &CommunityView| view.channels.len() == CHANNELS.len() && view.channels.iter().all(joined);
        self.sees(id, all).await
    }

    /// What works for the account that is logged in.
    async fn modules(&self) -> Modules {
        let modules = self.phone.core.online.with(|modules| async { Ok(modules) });
        modules.await.unwrap()
    }

    /// Sends a message to a channel, whose event this gives. The channel shows
    /// as joined a moment before it is settled who gets its keys.
    async fn sends(&self, room: &RoomId, content: Value) -> EventId {
        let matrix = self.modules().await.login.device.matrix;
        for _ in 0..2000 {
            if matrix.key_rule(room).is_some() {
                break;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        matrix.send_message(room, "m.room.message", content).await.unwrap()
    }

    /// Waits until the phone has the message.
    async fn gets(&self, room: &RoomId, event: &EventId) -> MessageRecord {
        let (archive, channel) = (self.modules().await.archive, ConversationId::of_channel(room));
        for _ in 0..2000 {
            if let Some(message) = archive.message_of_event(&channel, event).await.unwrap() {
                return message;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the message does not come");
    }

    /// The phone has the message like that from now on.
    async fn keeps(&self, message: &MessageRecord) {
        let puts = Mutation::PutMessage(message.clone());
        self.modules().await.archive.commit(vec![puts]).await.unwrap();
    }

    /// The phone has a network again, or loses it.
    async fn has_network(&self, has: bool) {
        let core = &self.phone.core;
        core.set_network(if has { NetworkKind::Wifi } else { NetworkKind::None });
        let mut connection = core.online.connection();
        let is_so = |now: &Connection| (*now == Connection::NoNetwork) != has;
        connection.wait_for(is_so).await.unwrap();
    }
}

/// An encrypted community of Alice with Bob in all of its channels, one of
/// which a test is about.
struct Two {
    world: World,
    id: String,
    alice: App,
    bob: App,
    room: RoomId,
}

impl Two {
    async fn meet_in(channel: &str) -> Self {
        let world = World::new();
        let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
        let id = alice.creates("读书会", JoinMode::Approval).await;
        bob.api.apply_to_community(id.clone(), None).await.unwrap();
        let mut asking = List::of(applications(&alice.phone.core, &named(&id).unwrap())).await;
        asking.until(|people| !people.is_empty()).await;
        let page = alice.opens(&id).await;
        let invites = page.approve_application(bob.user.clone()).await.unwrap();
        assert_eq!(invites.wait().await.unwrap(), invited(&bob.user, &CHANNELS));
        let mut channels = bob.is_in(&id).await.channels.into_iter();
        let room = channels.find(|view| view.key == channel).unwrap().room_id;
        // What comes from now on is not from the moment in which he joined.
        world.clock.advance(Duration::from_secs(1));
        Self {
            world,
            id,
            alice,
            bob,
            room: RoomId::new(room.unwrap()),
        }
    }
}

/// `message`, of which this phone doubts who wrote it.
fn doubted(mut message: MessageRecord, doubt: Doubt) -> MessageRecord {
    let marks = Marks {
        doubt: Some(doubt),
        ..Marks::default()
    };
    assert!(message.set_marks(&marks));
    message
}

/// What the community's server does by itself, where a test has to do it.
struct Reconciler {
    service: FakeMatrixClient,
    space: RoomId,
}

impl Reconciler {
    async fn of(world: &World, id: &str) -> Self {
        Self {
            service: world.matrix.logged_in_client("usir-service").await,
            space: named(id).unwrap().space_id,
        }
    }

    async fn state(&self, event_type: &str) -> RoomEvent {
        let state = self.service.room_state(&self.space).await.unwrap();
        let event = state.into_iter().find(|event| event.event_type == event_type);
        event.unwrap()
    }

    /// Says something else in the community's status.
    async fn says(&self, key: &str, value: Value) {
        let mut status = self.state(STATUS).await.content;
        status[key] = value;
        let status = StateEvent::new(STATUS, status);
        self.service.send_state(&self.space, status).await.unwrap();
    }

    /// Waits for settings like that and applies them.
    async fn applies(&self, so: impl Fn(&Value) -> bool) {
        loop {
            let settings = self.state(SETTINGS).await;
            if so(&settings.content) {
                return self.says("processed_event_id", json!(settings.event_id)).await;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    }

    /// Says that `app` waits for the invitations to these channels since it
    /// was in the community, which is now.
    async fn waits(&self, app: &App, channels: &[&str]) -> i64 {
        let since = app.phone.core.clock.now().as_millis();
        let waits = json!([{ "user_id": app.user, "since_ts": since, "channels": channels }]);
        self.says("pending_invites", waits).await;
        since
    }
}

/// How the invitations of `user` went when nothing stopped them.
fn invited(user: &str, channels: &[&str]) -> Vec<InviteBatch> {
    vec![InviteBatch {
        user_id: user.to_owned(),
        invited: channels.iter().map(|&channel| channel.to_owned()).collect(),
        stopped: None,
    }]
}

/// What a call changes the list has when the call returns.
#[tokio::test]
async fn what_the_user_does_shows_at_once() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let (mut hers, mut his) = (alice.communities().await, bob.communities().await);
    assert_eq!((hers.now(), his.now()), (&[][..], &[][..]));

    let id = alice.creates("读书会", JoinMode::Open).await;
    let [view] = hers.now() else {
        panic!("it is not there");
    };
    assert_eq!((&view.community_id, view.role), (&id, CommunityRole::Owner));
    assert_eq!((view.name.as_str(), view.state), ("读书会", CommunityState::Member));
    assert_eq!(view.description.as_deref(), Some("每周一本"));
    assert_eq!(view.settings.as_ref().unwrap().retention_days, 30);

    bob.api.join_community(id.clone()).await.unwrap();
    let [view] = his.now() else {
        panic!("it is not there");
    };
    assert_eq!((view.role, view.state), (CommunityRole::Member, CommunityState::Member));
    let page = bob.opens(&id).await;
    page.set_nickname(Some("小波".to_owned())).await.unwrap();
    assert_eq!(his.now()[0].nickname.as_deref(), Some("小波"));
    page.set_nickname(None).await.unwrap();
    // A sync that says once more that he has it can come after that.
    his.until(|views| views[0].nickname.is_none()).await;
    for _ in 0..2 {
        bob.api.leave_community(id.clone()).await.unwrap();
        let [view] = his.now() else {
            panic!("it stays in the list");
        };
        assert_eq!((view.state, view.actions.len()), (CommunityState::Left, 0));
    }
    // A community is never without an owner.
    let refused = alice.api.leave_community(id).await.unwrap_err();
    assert_eq!(refused.code, M_FORBIDDEN);
}

#[tokio::test]
async fn those_come_first_that_the_user_is_a_member_of() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let mut list = alice.communities().await;
    for name in ["C", "A", "D", "B"] {
        let id = bob.creates(name, JoinMode::Open).await;
        alice.api.join_community(id.clone()).await.unwrap();
        if ["B", "C"].contains(&name) {
            alice.api.leave_community(id).await.unwrap();
        }
    }
    let names = |views: &[CommunityView]| -> Vec<String> { views.iter().map(|view| view.name.clone()).collect() };
    let in_order = ["A", "D", "B", "C"];
    assert_eq!(names(list.now()), in_order);
    assert_eq!(names(&alice.communities().await.items), in_order);
}

/// An invitation that ends takes a community off the list that the user was
/// never in.
#[tokio::test]
async fn a_page_shows_a_community_until_it_goes_off_the_list() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    let refused = bob.api.open_community(id.clone()).await.err().unwrap();
    assert_eq!(refused.code, NOT_FOUND);

    let invites = alice.opens(&id).await.invite(bob.user.clone()).await.unwrap();
    assert_eq!(invites.wait().await.unwrap(), invited(&bob.user, &[]));
    let before = bob.is(&id, CommunityState::Invited).await;
    assert!(before.invited_by.is_some());

    let (mut list, page) = (bob.communities().await, bob.opens(&id).await);
    assert_eq!(list.now(), std::slice::from_ref(&before));
    let mut views = Heard::of(page.shown());
    assert_eq!(views.next().await.as_ref(), Some(&before));
    bob.api.leave_community(id.clone()).await.unwrap();
    assert_eq!(list.now(), []);
    let left = CommunityView {
        state: CommunityState::Left,
        invited_by: None,
        ..before
    };
    // A page that opens too late is told so as well.
    let mut late = Heard::of(page.shown());
    for views in [&mut views, &mut late] {
        assert_eq!((views.next().await.as_ref(), views.next().await), (Some(&left), None));
    }
}

#[tokio::test]
async fn people_come_and_go() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Approval).await;
    let (hers, community) = (&alice.phone.core, named(&id).unwrap());
    let page = alice.opens(&id).await;
    let mut asking = List::of(applications(hers, &community)).await;
    let mut people = List::of(members(hers, &community)).await;
    let mut out = List::of(banned(hers, &community)).await;
    assert_eq!((asking.now().len(), people.now().len(), out.now().len()), (0, 1, 0));

    // He asks twice; the first time she says no.
    for (answer, no) in [("我喜欢推理小说", Some("下个月再来")), ("现在是下个月了", None)] {
        let asks = bob.api.apply_to_community(id.clone(), Some(answer.to_owned()));
        asks.await.unwrap();
        assert_eq!(bob.shows(&id).await.state, CommunityState::Applied);
        let [asked] = asking.until(|people| !people.is_empty()).await else {
            panic!("only one of them asked");
        };
        assert_eq!((&asked.user_id, asked.answer.as_deref()), (&bob.user, Some(answer)));
        assert!(asked.applied_at_ms.is_some());
        if let Some(no) = no {
            let rejects = page.reject_application(bob.user.clone(), Some(no.to_owned()));
            rejects.await.unwrap();
            let rejected = bob.is(&id, CommunityState::Rejected).await;
            assert_eq!(rejected.reason.as_deref(), Some(no));
        } else {
            let invites = page.approve_application(bob.user.clone()).await.unwrap();
            assert_eq!(invites.wait().await.unwrap(), invited(&bob.user, &CHANNELS));
        }
        asking.until(|people| people.is_empty()).await;
    }

    // Only she sees who the members are and has a say.
    bob.is_in(&id).await;
    let [owner, member] = people.until(|people| people.len() == 2 && !people[1].invited).await else {
        panic!("there are two of them");
    };
    assert_eq!((owner.role, owner.is_me), (CommunityRole::Owner, true));
    assert_eq!((member.role, member.is_me), (CommunityRole::Member, false));
    assert_eq!(
        (&owner.user_id, &member.user_id),
        (&Some(alice.user.clone()), &Some(bob.user.clone()))
    );
    assert!(owner.actions.is_empty() && member.actions.contains(&MemberAction::Ban));
    let his = List::of(members(&bob.phone.core, &community)).await.items;
    let shown = his
        .iter()
        .map(|member| (member.is_me, member.user_id.is_some(), member.actions.len()));
    assert_eq!(shown.collect::<Vec<_>>(), [(false, false, 0), (true, false, 0)]);

    let bans = page.ban(bob.user.clone(), Some("广告".to_owned()));
    bans.await.unwrap();
    let [gone] = out.until(|people| !people.is_empty()).await else {
        panic!("only one of them is banned");
    };
    assert_eq!((&gone.user_id, &gone.banned_by), (&bob.user, &Some(alice.user.clone())));
    assert_eq!(gone.reason.as_deref(), Some("广告"));
    let view = bob.is(&id, CommunityState::Banned { by_operator: false }).await;
    assert_eq!(view.reason.as_deref(), Some("广告"));
    people.until(|people| people.len() == 1).await;
    page.unban(bob.user.clone()).await.unwrap();
    out.until(|people| people.is_empty()).await;
}

/// The list of members does not have them. Ordinary members see no account
/// IDs, so they hear only that there is somebody.
#[tokio::test]
async fn somebody_is_only_in_a_channel() {
    let Two {
        world,
        id,
        alice,
        bob,
        room,
    } = Two::meet_in("general").await;
    let carol = App::of(&world, "carol").await;
    world
        .matrix
        .force_join(&room, &UserId::new(carol.user.clone()))
        .unwrap();
    for (app, user_ids) in [(&alice, vec![carol.user]), (&bob, Vec::new())] {
        let hint = CommunityHint::Outsiders { user_ids };
        let warns = app.sees(&id, |view| view.hints.contains(&hint));
        world.meanwhile(Duration::from_secs(20), warns).await;
    }
}

/// The app of the one who let them in may be gone.
#[tokio::test]
async fn an_admin_invites_those_who_wait() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Approval).await;
    let (page, community) = (alice.opens(&id).await, named(&id).unwrap());
    let user = UserId::new(bob.user.clone());
    world.matrix.force_join(&community.space_id, &user).unwrap();
    let mut waiting = List::of(waiting(&alice.phone.core, &community)).await;
    assert_eq!(waiting.now(), []);

    let reconciler = Reconciler::of(&world, &id).await;
    let since_ms = reconciler.waits(&bob, &CHANNELS).await;
    let expected = WaitingMember {
        user_id: bob.user.clone(),
        display_name: None,
        since_ms,
        channels: CHANNELS.map(str::to_owned).to_vec(),
        continued_here: false,
        identity_changed: false,
    };
    assert_eq!(waiting.until(|people| !people.is_empty()).await, [expected]);
    let hint = CommunityHint::MembersWaiting { count: 1 };
    assert!(alice.shows(&id).await.hints.contains(&hint));

    // Stopped before anything went out.
    let everyone = || vec![bob.user.clone()];
    let stopped = page.complete_invites(everyone()).await.unwrap();
    stopped.cancel().await.unwrap();
    assert_eq!(stopped.wait().await.unwrap_err().kind, ErrorKind::Cancelled);

    let invites = page.complete_invites(everyone()).await.unwrap();
    assert_eq!(invites.wait().await.unwrap(), invited(&bob.user, &CHANNELS));
    bob.is_in(&id).await;
    // Nothing came up about who he is.
    let unasked = page.confirm_identity(bob.user.clone()).await.unwrap_err();
    assert_eq!(unasked.code, NOT_FOUND);
}

/// A change is in effect when the community's server has applied it.
#[tokio::test]
async fn a_change_waits_for_the_server() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会", JoinMode::Open).await;
    let (page, reconciler) = (alice.opens(&id).await, Reconciler::of(&world, &id).await);
    let mut views = Heard::of(page.shown());
    let week = CommunityChange::Retention { days: 7 };
    let applied = reconciler.applies(|settings| settings["retention_days"] == 7);
    let (effect, ()) = tokio::join!(page.change(week.clone()), applied);
    assert_eq!(effect.unwrap(), ChangeEffect::Applied);
    let days = |view: &CommunityView| view.settings.as_ref().unwrap().retention_days;
    views.until(|view| days(view) == 7).await;
    // It is so already.
    assert_eq!(page.change(week).await.unwrap(), ChangeEffect::Applied);
}

/// What the app calls a change is what the engine makes.
#[test]
fn the_engine_makes_the_change_that_the_app_asks_for() {
    use CommunityChange as Asked;
    let text = |text: &str| text.to_owned();
    let bob = || UserId::new("@bob:hs1.usir.test");
    let user_id = || bob().into_string();
    let (key, name) = (|| text("general"), || text("闲聊"));
    let (admins, invite) = (usir_community::FileUploaders::Admins, usir_types::JoinMode::Invite);
    let until = Timestamp::from_millis(5);
    let (lang, tags, category) = (|| text("zh"), || vec![text("推理")], || text("learning"));
    let (uploaders, join_mode) = (FileUploaders::Admins, JoinMode::Invite);
    let (user, until_ms, position) = (bob(), until.as_millis(), 2);
    #[rustfmt::skip]
    let changes = [
        (Asked::Name { name: name() }, Change::Name(name())),
        (Asked::Description { description: Some(name()) }, Change::Description(Some(name()))),
        (Asked::Picture { path: None }, Change::Avatar(None)),
        (Asked::JoinMode { join_mode }, Change::JoinMode(invite)),
        (Asked::Retention { days: 7 }, Change::Retention { days: 7 }),
        (Asked::HistoryVisible { visible: true }, Change::HistoryVisible(true)),
        (Asked::FileUploaders { uploaders }, Change::FileUploaders(admins)),
        (Asked::AddChannel { name: name() }, Change::AddChannel { name: name() }),
        (Asked::RenameChannel { key: key(), name: name() }, Change::RenameChannel { key: key(), name: name() }),
        (Asked::MoveChannel { key: key(), position }, Change::MoveChannel { key: key(), position: 2 }),
        (Asked::RemoveChannel { key: key() }, Change::RemoveChannel { key: key() }),
        (Asked::MakeAdmin { user_id: user_id() }, Change::MakeAdmin(bob())),
        (Asked::RevokeAdmin { user_id: user_id() }, Change::RevokeAdmin(bob())),
        (Asked::TransferTo { user_id: user_id() }, Change::TransferTo(bob())),
        (Asked::Mute { user_id: user_id(), until_ms }, Change::Mute { user, until }),
        (Asked::Unmute { user_id: user_id() }, Change::Unmute(bob())),
        (Asked::MuteAll { muted: true }, Change::MuteAll(true)),
        (
            Asked::List { category: category(), tags: tags(), lang: lang() },
            Change::List { category: category(), tags: tags(), lang: lang() },
        ),
        (Asked::Unlist, Change::Unlist),
        (Asked::JoinQuestion { question: Some(name()) }, Change::JoinQuestion(Some(name()))),
        (Asked::Dissolve, Change::Dissolve),
    ];
    for (asked, expected) in changes {
        assert_eq!(for_engine(asked, None), expected);
    }
    let picture = usir_community::Picture {
        uri: usir_types::MediaUri::parse("mxc://hs1.usir.test/picture").unwrap(),
        claim_id: text("mc_1"),
    };
    let asked = Asked::Picture { path: Some(name()) };
    assert_eq!(for_engine(asked, Some(picture.clone())), Change::Avatar(Some(picture)));
}

/// What only the owner and the admins may do.
#[tokio::test]
async fn announcements_are_pinned_and_files_counted_for_the_owner() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    let community = named(&id).unwrap();
    bob.api.join_community(id.clone()).await.unwrap();
    let (hers, his) = (alice.opens(&id).await, bob.opens(&id).await);

    let file = file_of(
        &UserId::new(alice.user.clone()),
        "file",
        "files",
        2_000,
        Timestamp::from_millis(1),
    );
    world.server.add_file(&community.space_id, file);
    let owner = &List::of(members(&alice.phone.core, &community)).await.items[0];
    let usage = MemberFileUsage {
        handle: owner.handle.clone(),
        user_id: alice.user.clone(),
        display_name: owner.display_name.clone(),
        used_bytes: 2_000,
    };
    assert_eq!(hers.file_usage().await.unwrap(), [usage]);

    let mut channels = alice.is_in(&id).await.channels.into_iter();
    let news = channels.find(|channel| channel.kind == ChannelKind::Announcement);
    let news = RoomId::new(news.unwrap().room_id.unwrap());
    let matrix = alice.phone.core.account.state().login.unwrap().device.matrix;
    let text = json!({ "msgtype": "m.text", "body": "周五见" });
    let said = matrix.send_message(&news, "m.room.message", text).await.unwrap();
    let pinned = async || {
        let state = matrix.room_state(&news).await.unwrap();
        let pinned = state
            .into_iter()
            .find(|event| event.event_type == "m.room.pinned_events");
        pinned.unwrap().content["pinned"].clone()
    };
    let said = said.into_string();
    hers.pin_announcement(said.clone()).await.unwrap();
    assert_eq!(pinned().await, json!([said]));
    hers.unpin_announcement(said.clone()).await.unwrap();
    assert_eq!(pinned().await, json!([]));

    for refused in [
        his.file_usage().await.map(drop),
        his.pin_announcement(said.clone()).await,
        his.unpin_announcement(said).await,
        his.remove_member(alice.user.clone(), None).await,
        his.ban(alice.user.clone(), None).await,
        his.unban(alice.user.clone()).await,
        his.change(CommunityChange::MuteAll { muted: true }).await.map(drop),
    ] {
        assert_eq!(refused.unwrap_err().code, M_FORBIDDEN);
    }
    let removes = hers.remove_member(bob.user.clone(), Some("再见".to_owned()));
    removes.await.unwrap();
    let view = bob.is(&id, CommunityState::Removed { by_operator: false }).await;
    assert_eq!(view.reason.as_deref(), Some("再见"));
}

/// The listing is the owner's; whether the directory takes it is the
/// directory's.
#[tokio::test]
async fn the_owner_asks_what_the_directory_made_of_the_listing() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    bob.api.join_community(id.clone()).await.unwrap();
    let (hers, his) = (alice.opens(&id).await, bob.opens(&id).await);
    let never = ListingStatus {
        state: ListingState::NotListed,
        since_ms: None,
        answered_at_ms: None,
        removal: None,
        directory: hers.listing_status().await.unwrap().directory,
    };
    assert!(never.directory.is_some());
    assert_eq!(hers.listing_status().await.unwrap(), never);

    use usir_types::server_api::{ListingRefusal as Why, ListingState as There, ListingStatus as Status, Removal};
    let refused = |reason| ListingState::Refused { reason };
    for (state, shown) in [
        (There::Waiting, ListingState::Waiting),
        (There::NoAnswer, ListingState::NoAnswer),
        (There::Taken, ListingState::Taken),
        (There::Unreachable, ListingState::Unreachable),
        (There::Refused(Why::Removed), refused(ListingRefusal::CommunityRemoved)),
        (
            There::Refused(Why::ServerRefused),
            refused(ListingRefusal::ServerRefused),
        ),
        (There::Refused(Why::InviteOnly), refused(ListingRefusal::InviteOnly)),
        (There::Refused(Why::Other), refused(ListingRefusal::Other)),
    ] {
        let status = Status {
            state,
            since: Some(Timestamp::from_millis(1)),
            answered: Some(Timestamp::from_millis(2)),
            removal: None,
            directory: None,
        };
        world
            .server
            .set_listing_status(&named(&id).unwrap().space_id, Some(status));
        let expected = ListingStatus {
            state: shown,
            since_ms: Some(1),
            answered_at_ms: Some(2),
            removal: None,
            directory: None,
        };
        assert_eq!(hers.listing_status().await.unwrap(), expected);
    }

    // Its operators say why they removed it.
    let removed = Status {
        state: There::Refused(Why::Removed),
        since: Some(Timestamp::from_millis(4)),
        answered: Some(Timestamp::from_millis(5)),
        removal: Some(Removal {
            at: Timestamp::from_millis(3),
            reason: Some(usir_types::ReportReason::Scam),
            message: Some("先把骗钱的公告删掉。".to_owned()),
        }),
        directory: Some("directory.example.org".to_owned()),
    };
    world
        .server
        .set_listing_status(&named(&id).unwrap().space_id, Some(removed));
    let shown = hers.listing_status().await.unwrap();
    assert_eq!(shown.directory.as_deref(), Some("directory.example.org"));
    let removal = shown.removal.expect("what they wrote");
    assert!(!format!("{removal:?}").contains("骗钱"));
    let expected = ListingRemoval {
        removed_at_ms: 3,
        reason: Some(ReportReason::Scam),
        message: Some("先把骗钱的公告删掉。".to_owned()),
    };
    assert_eq!(removal, expected);
    assert_eq!(his.listing_status().await.unwrap_err().code, M_FORBIDDEN);
    world.server.set_info(|info| info.directory = false);
    let none = hers.listing_status().await.unwrap_err();
    assert_eq!(
        (none.kind, none.code.as_str()),
        (ErrorKind::Unavailable, USIR_DIRECTORY_UNAVAILABLE)
    );
}

/// The operator of its server closes it, and then thinks better of it.
#[tokio::test]
async fn a_community_that_is_being_closed_says_until_when() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Approval).await;
    let (page, space) = (alice.opens(&id).await, named(&id).unwrap().space_id);
    let before = alice.is_in(&id).await;
    let until = Timestamp::from_millis(1_798_070_400_000);
    let asks = || bob.api.apply_to_community(id.clone(), None);

    world.server.close_community(&space, Some(until)).unwrap();
    let closing = CommunityView {
        dissolves_at_ms: Some(until.as_millis()),
        actions: vec![CommunityAction::Dissolve, CommunityAction::Report],
        ..before.clone()
    };
    assert_eq!(alice.sees(&id, |view| view.dissolves_at_ms.is_some()).await, closing);
    let preview = bob.api.preview_community(id.clone()).await.unwrap();
    assert_eq!(preview.dissolves_at_ms, closing.dissolves_at_ms);
    let muted = page.change(CommunityChange::MuteAll { muted: true }).await;
    for refused in [asks().await, muted.map(drop)] {
        assert_eq!(refused.unwrap_err().code, M_FORBIDDEN);
    }

    world.server.close_community(&space, None).unwrap();
    assert_eq!(alice.sees(&id, |view| view.dissolves_at_ms.is_none()).await, before);
    let preview = bob.api.preview_community(id.clone()).await.unwrap();
    assert_eq!(preview.dissolves_at_ms, None);
    asks().await.unwrap();
    bob.is(&id, CommunityState::Applied).await;
}

/// Why the operator closes it is between them and the owner.
#[tokio::test]
async fn only_the_owner_gets_to_know_why_a_community_is_being_closed() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    bob.api.join_community(id.clone()).await.unwrap();
    let (hers, his) = (alice.opens(&id).await, bob.opens(&id).await);
    let space = named(&id).unwrap().space_id;
    assert_eq!(hers.closing().await.unwrap(), None);

    let nothing_told = CommunityClosing {
        since_ms: world.clock.now().as_millis(),
        reason: None,
        message: None,
    };
    let until = Timestamp::from_millis(1_798_070_400_000);
    world.server.close_community(&space, Some(until)).unwrap();
    assert_eq!(hers.closing().await.unwrap(), Some(nothing_told.clone()));

    let (reason, words) = (usir_types::ReportReason::Scam, "刷单的广告。\n三次了。");
    world.server.tell_owner(&space, Some(reason), Some(words));
    let told = CommunityClosing {
        reason: Some(ReportReason::Scam),
        message: Some(words.to_owned()),
        ..nothing_told
    };
    assert!(!format!("{told:?}").contains(words), "a log does not show them");
    // She still gets to know it when her account is suspended for it.
    for suspended in [false, true] {
        world.suspend(&UserId::new(alice.user.clone()), suspended);
        assert_eq!(hers.closing().await.unwrap().as_ref(), Some(&told));
    }
    assert_eq!(his.closing().await.unwrap(), None);

    world.server.close_community(&space, None).unwrap();
    assert_eq!(hers.closing().await.unwrap(), None);
    world.server.set_reachable(false);
    assert_eq!(hers.closing().await.unwrap_err().kind, ErrorKind::Network);
}

/// Another phone has taken over: what this one kept is there to read.
#[tokio::test]
async fn without_a_login_the_app_shows_what_the_phone_kept() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会", JoinMode::Open).await;
    let (page, community) = (alice.opens(&id).await, named(&id).unwrap());
    let before = alice.is_in(&id).await;
    let hers = &alice.phone.core;
    let owner = List::of(members(hers, &community)).await.items.remove(0);
    let mut list = alice.communities().await;
    assert!(!before.actions.is_empty());

    let new = logged_in(&world).await;
    new.auth.complete_takeover().await.unwrap();
    let kept = CommunityView {
        actions: Vec::new(),
        ..before
    };
    let views = list.until(|views| views.iter().all(|view| view.actions.is_empty()));
    assert_eq!(views.await, std::slice::from_ref(&kept));
    let mut views = Heard::of(page.shown());
    assert_eq!(views.next().await, Some(kept));
    let [shown] = &List::of(members(hers, &community)).await.items[..] else {
        panic!("there is only her");
    };
    let handle = shown.handle.clone();
    assert_eq!(shown, &MemberEntry { handle, ..owner });
    assert_eq!(List::of(applications(hers, &community)).await.items, []);
    assert_eq!(List::of(waiting(hers, &community)).await.items, []);
    assert_eq!(List::of(banned(hers, &community)).await.items, []);

    let invites = page.invite("@bob:fake.usir.test".to_owned()).await.unwrap();
    for refused in [
        invites.wait().await.map(drop),
        page.set_nickname(None).await,
        page.change(CommunityChange::Dissolve).await.map(drop),
        alice.api.leave_community(id).await,
    ] {
        assert_eq!(refused.unwrap_err(), UsirError::no_session());
    }
}

/// While the user looks at a community of another server.
#[tokio::test]
async fn an_open_community_says_whether_its_server_answers() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let space = named(&alice.creates("读书会", JoinMode::Open).await).unwrap().space_id;
    let id = elsewhere(space.as_str()).id();
    world.server.set_server_answers(ELSEWHERE, false);
    bob.api.join_community(id.clone()).await.unwrap();
    let is_warned = |views: &[CommunityView]| views[0].hints.contains(&CommunityHint::ServerUnreachable);
    let mut list = bob.communities().await;
    assert!(!is_warned(list.now()));
    let page = bob.opens(&id).await;
    list.until(is_warned).await;
    drop(page);
    world.clock.advance(Duration::from_secs(180));
    list.until(|views| !is_warned(views)).await;
}
