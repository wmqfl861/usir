// SPDX-License-Identifier: AGPL-3.0-only

//! What works for whoever is logged in.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use futures::future::{pending, ready};
use futures::stream::{self, once};
use serde_json::Value;
use usir_community::Role;
use usir_dm::codes::FILE_TOO_LARGE;
use usir_dm::delivery::{Delivery, OutgoingStatus, Path, RECORD_MODULE};
use usir_dm::engine::{ChatAlert, ChatState, MessageProgress, StartChat};
use usir_dm::view::{self, ChatRow, ChatView};
use usir_security::provider::SetUp;
use usir_testkit::clock::PhoneClock;
use usir_types::archive::{Mutation, Window};
use usir_types::clock::timeout;
use usir_types::server_api::NewCommunity;
use usir_types::{Archive, CommunityRef, ConversationId, JoinMode, Result, RoomId, error};

use super::*;
use crate::SystemClock;
use crate::test_phone::{BOB, by_mail, keys_phone};

/// What brings the keys of an account back.
pub(super) const PASSWORD: &str = "correct horse battery";

impl App {
    /// The app on a phone of the account with that address, once it has set
    /// itself up.
    pub(super) async fn set_up(world: &World, email: &str) -> Self {
        Self::set_up_with(Arc::new(world.clock.clone()), world, email).await
    }

    /// The same on a phone that has `clock`.
    pub(super) async fn set_up_with(clock: Arc<dyn Clock>, world: &World, email: &str) -> Self {
        let app = Self::with_clock(Phone::new(world), clock).await;
        world.log_in(&app.account, email).await.unwrap();
        app.has_set_up(SetUp::Ready).await;
        app.chats_are_set_up(world).await;
        app
    }

    /// The same, where the user has set [`PASSWORD`] for the next phone.
    pub(super) async fn set_up_with_password(world: &World, email: &str) -> Self {
        let app = Self::set_up(world, email).await;
        // After [`Online::set_recovery`] the phone would set itself up once
        // more, while the test goes on.
        let identity = app.modules().await.identity;
        identity.set_recovery(PASSWORD).await.unwrap();
        app
    }

    /// Waits until the phone has set itself up as far as that.
    pub(super) async fn has_set_up(&self, how_far: SetUp) {
        let now = self.modules().await.set_up;
        eventually(move || *now.borrow() == Some(how_far)).await;
    }

    /// The user types `secret` on this phone.
    pub(super) async fn recover(&self, secret: &str) {
        let room_keys = self.online.restore_from_server(Some(secret)).await.unwrap();
        assert!(room_keys.await.unwrap().is_some());
    }

    /// What works for the account now.
    pub(super) async fn modules(&self) -> Modules {
        self.online.with(|modules| async { Ok(modules) }).await.unwrap()
    }

    /// The user leaves the app for so long that iOS suspends it, and comes
    /// back after `meanwhile`. The device stays open, and the modules begin
    /// anew.
    pub(super) async fn is_suspended_for_a_while(&self, world: &World, meanwhile: impl FnOnce()) {
        self.host.set_lifecycle(LifecycleState::Background);
        takes(world, SECOND, self.online.rest_in_background()).await;
        meanwhile();
        self.host.set_lifecycle(LifecycleState::Foreground);
        self.shows(Connection::Connected).await;
    }

    pub(super) async fn is_at_work(&self) -> bool {
        matches!(self.online.present().await.unwrap(), Present::AtWork(_))
    }

    /// Follows the direct chats.
    pub(super) async fn chats(&self) -> Chats {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let mut lists = self.online.follow(|present| match present.archive() {
            Some(archive) => view::chats(archive.clone(), Arc::new(SystemClock)),
            None => stream::pending().boxed(),
        });
        let chats = Arc::clone(&shown);
        tokio::spawn(async move {
            while let Some(list) = lists.next().await {
                *chats.lock().unwrap() = list;
            }
        });
        Chats { shown }
    }

    pub(super) async fn send(&self, chat: &ConversationId, body: &str) {
        let content = json!({ "msgtype": "m.text", "body": body });
        let Value::Object(content) = content else {
            unreachable!()
        };
        let sent = self
            .online
            .with(|modules| async move { modules.chats.send(chat, content, None).await });
        sent.await.unwrap();
    }

    /// What the messages of a conversation say.
    pub(super) async fn says(&self, conversation: &ConversationId) -> Vec<String> {
        said(&*self.modules().await.archive, conversation).await
    }
}

/// What the messages of a conversation in the archive say.
pub(super) async fn said(archive: &dyn Archive, conversation: &ConversationId) -> Vec<String> {
    let latest = Window::Latest { limit: 100 };
    let messages = archive.messages(conversation, latest).await.unwrap();
    let messages = messages.iter().filter(|message| !message.is_note());
    let body = |content: &Value| content["body"].as_str().unwrap().to_owned();
    messages.map(|message| body(&message.content)).collect()
}

pub(super) struct Chats {
    shown: Arc<Mutex<Vec<ChatRow>>>,
}

impl Chats {
    #[track_caller]
    pub(super) fn is(&self, chat: &ConversationId, state: ChatState) -> impl Future<Output = ()> {
        self.show(chat, move |view| view.state == state)
    }

    /// Waits until `alert` is all that is wrong with `chat`.
    #[track_caller]
    pub(super) fn warns(&self, chat: &ConversationId, alert: ChatAlert) -> impl Future<Output = ()> {
        self.show(chat, move |view| view.alerts == [alert])
    }

    #[track_caller]
    fn show(&self, chat: &ConversationId, so: impl Fn(&ChatView) -> bool) -> impl Future<Output = ()> {
        let (shown, chat) = (Arc::clone(&self.shown), chat.clone());
        let is_so = move |row: &ChatRow| row.chat.id == chat && so(&row.chat);
        eventually(move || shown.lock().unwrap().iter().any(&is_so))
    }
}

/// Lets time go by until `so`.
pub(super) async fn in_time<F: Future<Output = bool>>(world: &World, so: impl Fn() -> F) {
    for _ in 0..2000 {
        if so().await {
            return;
        }
        time_goes_by(world, TENTH).await;
    }
    panic!("it does not happen");
}

/// A step of the time that goes by.
pub(super) const TENTH: Duration = Duration::from_millis(100);
pub(super) const SECOND: Duration = Duration::from_secs(1);

pub(super) async fn time_goes_by(world: &World, step: Duration) {
    world.clock.advance(step);
    SystemClock.sleep(Duration::from_millis(5)).await;
}

/// Lets time go by in such steps until `call` is done, and gives how long
/// that took.
pub(super) async fn takes<T>(world: &World, step: Duration, call: impl Future<Output = T>) -> (T, Duration) {
    let before = world.clock.now();
    let time = async {
        loop {
            time_goes_by(world, step).await;
        }
    };
    let done = tokio::select! {
        done = call => done,
        () = time => unreachable!("it goes on for ever"),
    };
    (done, world.clock.now().saturating_duration_since(before))
}

impl App {
    /// Asks for a chat with the account of `other`.
    pub(super) async fn ask(&self, other: &App) -> ConversationId {
        let request = request_to(other);
        let chat = self
            .online
            .with(|modules| async move { modules.chats.start_chat(request).await });
        chat.await.unwrap()
    }

    /// The next modules: they are at work now, or will be.
    pub(super) fn next_modules(&self) -> BoxStream<'static, ()> {
        let begun = self.online.follow(|present| {
            let is_at_work = matches!(present, Present::AtWork(_));
            stream::iter(is_at_work.then_some(())).chain(stream::pending())
        });
        begun.boxed()
    }
}

/// Waits until a sync has brought `items` a request for a chat.
async fn a_request_comes(items: &mut BoxStream<'static, SyncItem>) {
    a_message_comes(items, usir_dm::events::REQUEST).await;
}

/// Waits until a sync has brought `items` a message of that type for this
/// device.
pub(super) async fn a_message_comes(items: &mut BoxStream<'static, SyncItem>, event_type: &str) {
    let is_it = |item: &SyncItem| match item {
        SyncItem::ToDevice(message) => message.event_type == event_type,
        _ => false,
    };
    while !is_it(&items.next().await.unwrap()) {}
}

pub(super) fn request_to(peer: &App) -> StartChat {
    request_to_user(peer.login().device.matrix.session().unwrap().user_id)
}

fn request_to_user(peer: UserId) -> StartChat {
    StartChat {
        peer,
        name: None,
        source: None,
        note: None,
        note_via_server_confirmed: false,
    }
}

/// `one` asks `other` for a chat, who agrees.
pub(super) async fn start_chat(one: &App, other: &App) -> ConversationId {
    let chat = one.ask(other).await;
    other.chats().await.is(&chat, ChatState::Incoming).await;
    let accepted = other.online.with(|modules| {
        let chat = chat.clone();
        async move { modules.chats.accept(&chat, false).await }
    });
    accepted.await.unwrap();
    for app in [one, other] {
        app.chats().await.is(&chat, ChatState::Active).await;
    }
    chat
}

/// The messages of `app` in `chat` that the other side has not confirmed.
pub(super) async fn waiting(app: &App, chat: &ConversationId) -> Vec<MessageProgress> {
    let chats = app.modules().await.chats;
    chats.progress(chat).next().await.unwrap()
}

/// Whether the server of `app` keeps a message of it for the other side of
/// `chat`.
pub(super) async fn is_on_the_server(app: &App, chat: &ConversationId) -> bool {
    let waiting = waiting(app, chat).await;
    waiting.iter().any(|message| message.paths.contains(&Path::Server))
}

/// Whether the other side has confirmed all messages of `app` in `chat`.
async fn has_receipts(app: &App, chat: &ConversationId) -> bool {
    waiting(app, chat).await.is_empty()
}

/// Until the account has an identity that has signed this phone, others take
/// it for one that somebody else may have logged in.
#[tokio::test]
async fn a_new_account_gets_its_identity() {
    let world = World::new();
    let granted = world.grant(ALICE).await;
    let (server, user) = (world.server.matrix(), &granted.user_id);
    // It arrives, and the phone does not hear of that.
    server.lose_next_identity_answer(user).unwrap();
    let app = App::open(&world, Phone::new(&world)).await;
    let entered = app.account.enter(&world.address(), &granted, &by_mail(ALICE)).await;
    entered.unwrap();
    let ((), wait) = takes(&world, SECOND, app.has_set_up(SetUp::Ready)).await;
    assert!(wait >= Duration::from_secs(60), "{wait:?}");
    let own = app.login().device.crypto.own_cross_signing().await.unwrap();
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
    assert_eq!(server.shown_identity(user), own.master_key);

    // It looks again once a day, and at once when the user says so.
    let modules = app.modules().await;
    let mut looked = modules.set_up.clone();
    looked.mark_unchanged();
    let (changed, wait) = takes(&world, Duration::from_secs(600), looked.changed()).await;
    changed.unwrap();
    let day = Duration::from_secs(24 * 60 * 60);
    assert!(wait > day / 2 && wait < day * 2, "{wait:?}");
    drop(modules.keys_may_change());
    looked.changed().await.unwrap();
}

/// Only while the phone is unlocked its key signs anything, and that is when
/// the user is back.
#[tokio::test]
async fn who_comes_back_has_their_identity_at_once() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    phone.edge.secrets.set_locked(true);
    let app = App::open(&world, phone).await;
    let set_up = app.modules().await.set_up;
    // After so many failures it waits for an hour.
    for _ in 0..280 {
        time_goes_by(&world, Duration::from_secs(30)).await;
    }
    assert_eq!(*set_up.borrow(), None);

    app.host.set_lifecycle(LifecycleState::Background);
    app.shows(Connection::Connecting).await;
    app.phone.edge.secrets.set_locked(false);
    app.host.set_lifecycle(LifecycleState::Foreground);
    let ((), wait) = takes(&world, TENTH, app.has_set_up(SetUp::Ready)).await;
    assert!(wait < Duration::from_secs(30), "{wait:?}");
}

/// A phone that takes the account over does this when it has it, and the one
/// before not any more.
#[tokio::test]
async fn only_the_phone_that_has_the_account_sets_it_up() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let mut looked = old.modules().await.set_up;
    looked.mark_unchanged();
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    eventually(|| old.account.state().new_phone.is_some()).await;
    all_rest().await;
    assert!(!looked.has_changed().unwrap());

    // The new one gives up, and another comes.
    new.account.log_out(false).await.unwrap();
    looked.changed().await.unwrap();
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    let set_up = new.modules().await.set_up;
    all_rest().await;
    assert_eq!(*set_up.borrow(), None);
    new.account.complete_takeover().await.unwrap();
    // Only the user has what opens the identity that the account has.
    new.has_set_up(SetUp::NotHeld).await;
    new.recover(PASSWORD).await;
    new.has_set_up(SetUp::Ready).await;
}

#[tokio::test]
async fn two_accounts_chat_with_each_other() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    alice.send(&chat, "one").await;
    in_time(&world, || async { bob.says(&chat).await == ["one"] }).await;

    // What is written while the other app is closed is there when it opens.
    // It may have to say goodbye to the other phone.
    let (phone, _) = takes(&world, TENTH, bob.close()).await;
    alice.send(&chat, "two").await;
    in_time(&world, || is_on_the_server(&alice, &chat)).await;
    let bob = App::open(&world, phone).await;
    in_time(&world, || async { bob.says(&chat).await == ["one", "two"] }).await;
    bob.send(&chat, "three").await;
    in_time(&world, || async { alice.says(&chat).await == ["one", "two", "three"] }).await;
}

/// Alice hides her address, so what goes to Bob directly goes through the
/// relay of her server. That says how large files can be there, or they can be
/// as large as the plan has it. It may be there for messages alone. What it
/// does not take can still go through the server, unless she does not want
/// that.
#[tokio::test]
async fn a_file_fits_through_the_relay_or_the_server() {
    const PLAN: i64 = 200 << 20;
    const STORED: i64 = 5000;
    for (says, relayed, larger) in [(None, PLAN, PLAN), (Some(1000), 1000, STORED), (Some(0), 0, STORED)] {
        let world = World::new();
        world.server.set_info(|info| {
            info.relay_max_file_bytes = says;
            info.limits.file_bytes = Some(STORED.unsigned_abs());
        });
        let alice = App::set_up(&world, ALICE).await;
        let bob = App::set_up(&world, BOB).await;
        let chat = start_chat(&alice, &bob).await;
        let chats = alice.modules().await.chats;
        chats.set_hide_ip(&chat, Some(true)).await.unwrap();
        let send = async |size: i64| {
            let info = json!({ "size": size, "org.usir.sha256": "A".repeat(43) });
            let content = json!({ "msgtype": "m.file", "body": "a file", "info": info });
            let content = content.as_object().unwrap().clone();
            chats.send_files(&chat, content, None, |_, _| Vec::new()).await
        };
        for (never_server, limit) in [(Some(true), relayed), (None, larger)] {
            chats.set_never_server(&chat, never_server).await.unwrap();
            let refused = send(limit + 1).await.unwrap_err();
            assert_eq!(refused.code, FILE_TOO_LARGE);
            assert_eq!(refused.params.unwrap().max_bytes, Some(limit));
            // It would fit, if the message had it.
            assert_eq!(send(limit).await.unwrap_err().code, error::codes::INVALID_INPUT);
        }
    }
}

/// Bob has not answered yet when he goes on with a new phone. The two are in a
/// community, so the next sync tells Alice's app of that phone, and the request
/// need not wait there until she looks again, which would be a day later.
#[tokio::test]
async fn a_request_reaches_the_peers_new_phone() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let old = App::set_up_with_password(&world, BOB).await;
    let community = alice.create_community().await;
    let server = world.server.matrix();
    server.force_join(&community.space_id, &old.user()).unwrap();
    let chat = alice.ask(&old).await;
    old.chats().await.is(&chat, ChatState::Incoming).await;

    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, BOB).await.unwrap();
    new.shows(Connection::Connected).await;
    new.recover(PASSWORD).await;
    let chats = new.chats().await;
    let comes = async {
        new.account.complete_takeover().await.unwrap();
        chats.is(&chat, ChatState::Incoming).await;
    };
    let ((), took) = takes(&world, SECOND, comes).await;
    assert!(took < Duration::from_secs(60 * 60), "{took:?}");
}

impl App {
    pub(super) async fn create_community(&self) -> CommunityRef {
        self.create_community_for(JoinMode::Open).await
    }

    /// Creates one that others come into as `join_mode` says.
    pub(super) async fn create_community_for(&self, join_mode: JoinMode) -> CommunityRef {
        let new = NewCommunity {
            name: "Book club".to_owned(),
            description: None,
            avatar: None,
            join_mode,
            retention_days: None,
        };
        let created = self.online.with(|modules| async move {
            let (community, updates) = modules.communities.engine().await.create(new).await?;
            modules.communities.tell(updates);
            Ok(community)
        });
        created.await.unwrap()
    }
}

#[tokio::test]
async fn the_communities_of_the_account_are_there() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let modules = app.modules().await;
    let mut updates = modules.communities.updates();
    let community = app.create_community().await;
    assert!(updates.next().await.is_some());
    let has_channels = |communities: Communities| {
        let space = community.space_id.clone();
        async move {
            let view = communities.engine().await.view(&space);
            view.is_some_and(|view| view.channels.len() == 3 && view.role == Role::Owner)
        }
    };
    in_time(&world, || has_channels(modules.communities.clone())).await;

    // They are there after a restart as well, without a server.
    drop((modules, updates));
    let phone = app.close().await;
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    let communities = app.modules().await.communities;
    in_time(&world, || has_channels(communities.clone())).await;
}

/// What a page shows goes on whoever logs in and out.
#[tokio::test]
async fn whoever_follows_something_sees_every_login() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let mut seen = app.online.follow(|present| {
        let now = match &present {
            Present::Nothing => "nothing".to_owned(),
            Present::Kept(kept) => format!("what is kept of {}", kept.user_id),
            Present::AtWork(modules) => format!("{} at work", modules.login.device_id),
        };
        once(ready(now)).chain(stream::pending())
    });
    assert_eq!(seen.next().await.unwrap(), "nothing");
    world.log_in(&app.account, ALICE).await.unwrap();
    let at_work = |app: &App| format!("{} at work", app.login().device_id);
    assert_eq!(seen.next().await.unwrap(), at_work(&app));
    // Something else about the account is none of its business.
    app.shows(Connection::Connected).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    eventually(|| app.account.state().new_phone.is_some()).await;
    assert_eq!(seen.next().now_or_never(), None);

    app.account.log_out(true).await.unwrap();
    let user = app.account.state().account.unwrap().user_id;
    assert_eq!(seen.next().await.unwrap(), format!("what is kept of {user}"));
    world.log_in(&app.account, ALICE).await.unwrap();
    assert_eq!(seen.next().await.unwrap(), at_work(&app));
    app.account.log_out(false).await.unwrap();
    assert_eq!(seen.next().await.unwrap(), "nothing");
    app.close().await;
    assert_eq!(seen.next().await, None);
}

#[tokio::test]
async fn a_notice_leads_to_its_conversation() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let community = alice.create_community().await;
    let modules = alice.modules().await;
    let engine = modules.communities.engine().await;
    let space = &community.space_id;
    in_time(&world, || ready(engine.view(space).unwrap().channels.len() == 3)).await;
    let channels = engine.view(space).unwrap().channels;
    drop((engine, modules));
    for channel in channels {
        let place = Place::Channel {
            community: community.clone(),
            key: channel.key,
        };
        assert_eq!(alice.online.place_of(&channel.room.unwrap()).await, Some(place));
    }

    // The user taps the notice of a request that came while the app was
    // closed.
    let request = request_to(&bob);
    let phone = bob.close().await;
    let chat = alice
        .online
        .with(|modules| async move { modules.chats.start_chat(request).await });
    let chat = chat.await.unwrap();
    let room = RoomId::new(chat.as_str().strip_prefix("dm/").unwrap());
    let place = Some(Place::Chat(chat));
    let bob = App::open(&world, phone).await;
    // What the app gives itself is to be longer than what a busy machine
    // takes, so the time goes by in small steps.
    let step = Duration::from_millis(10);
    assert_eq!(takes(&world, step, bob.online.place_of(&room)).await.0, place);

    // A room that is none of the account's: it might come with a sync,
    // unless there is none.
    let nowhere = RoomId::new("!nowhere:fake.usir.test");
    let (none, wait) = takes(&world, TENTH, bob.online.place_of(&nowhere)).await;
    assert_eq!(none, None);
    assert!(
        wait >= Duration::from_secs(3) && wait < Duration::from_secs(10),
        "{wait:?}"
    );
    bob.host.set_network(NetworkState::Offline);
    bob.shows(Connection::NoNetwork).await;
    assert_eq!(bob.online.place_of(&nowhere).await, None);
    assert_eq!(bob.online.place_of(&room).await, place);
    // And also once nobody is logged in.
    bob.account.log_out(true).await.unwrap();
    assert_eq!(bob.online.place_of(&room).await, place);
    assert_eq!(bob.online.place_of(&nowhere).await, None);
    bob.account.log_out(false).await.unwrap();
    assert_eq!(bob.online.place_of(&room).await, None);
}

#[tokio::test]
async fn unread_messages_are_counted() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let counts = Arc::new(Mutex::new(Vec::new()));
    let (mut unread, seen) = (bob.online.unread(), Arc::clone(&counts));
    tokio::spawn(async move {
        while let Some(count) = unread.next().await {
            seen.lock().unwrap().push(count);
        }
    });
    let are = |expected: &[u32]| *counts.lock().unwrap() == expected;
    eventually(|| are(&[0])).await;
    let chat = start_chat(&alice, &bob).await;
    alice.send(&chat, "one").await;
    in_time(&world, || ready(are(&[0, 1]))).await;
    alice.send(&chat, "two").await;
    in_time(&world, || ready(are(&[0, 1, 2]))).await;
    let read = bob.online.with(|modules| {
        let chat = chat.clone();
        async move {
            let latest = modules.archive.messages(&chat, Window::Latest { limit: 1 }).await?;
            modules.chats.mark_read(&chat, &latest[0].id).await
        }
    });
    read.await.unwrap();
    eventually(|| are(&[0, 1, 2, 0])).await;

    alice.send(&chat, "three").await;
    in_time(&world, || ready(are(&[0, 1, 2, 0, 1]))).await;
    bob.account.log_out(true).await.unwrap();
    all_rest().await;
    assert!(are(&[0, 1, 2, 0, 1]));
    bob.account.log_out(false).await.unwrap();
    eventually(|| are(&[0, 1, 2, 0, 1, 0])).await;
}

#[tokio::test]
async fn it_all_ends_with_the_login() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let nothing = |modules: Modules| async move {
        drop(modules);
        Ok(())
    };
    let without = app.online.with(nothing).await.unwrap_err();
    assert_eq!(without.code, error::codes::NO_SESSION);

    for email in [ALICE, BOB] {
        world.log_in(&app.account, email).await.unwrap();
        // Right after the login, too.
        let modules = app.modules().await;
        assert_eq!(modules.login.device_id, app.login().device_id);
        assert_eq!(
            Some(modules.user_id),
            app.account.state().account.map(|known| known.user_id)
        );
        let request = app.online.with(|modules| async move {
            let _modules = modules;
            pending::<Result<()>>().await
        });
        let (ended, logged_out) = tokio::join!(request, app.account.log_out(false));
        logged_out.unwrap();
        assert_eq!(ended.unwrap_err().code, error::codes::CLOSED);
        let after = app.online.with(nothing).await.unwrap_err();
        assert_eq!(after.code, error::codes::NO_SESSION);
        assert!(!app.is_at_work().await);
    }

    // In the background only the answer to a call can tell that it is over.
    // An app that was in front may still be asking for something.
    app.host.set_lifecycle(LifecycleState::Background);
    world.log_in(&app.account, ALICE).await.unwrap();
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.account.complete_takeover().await.unwrap();
    let ask = |modules: Modules| async move { modules.login.server.directory_categories().await };
    let refused = app.online.with(ask).await.unwrap_err();
    assert!(refused.is_login_over(), "{refused:?}");
    assert_eq!(stands(&app.account), (Phase::ReadOnly, Some(Reason::DeviceGone)));

    // Nobody holds the archive any more.
    let phone = app.close().await;
    App::open(&world, phone).await.close().await;
}

#[tokio::test]
async fn a_new_phone_answers_nobody_until_it_has_the_account() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    new.recover(PASSWORD).await;
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    // Those who wait for that keep nobody waiting.
    let rests = timeout(&SystemClock, Duration::from_secs(10), new.online.resting.rest()).await;
    drop(rests.expect("it waits for them").unwrap());
    new.shows(Connection::Connected).await;

    // The request goes to both.
    let chat = bob.ask(&old).await;
    old.chats().await.is(&chat, ChatState::Incoming).await;
    let chats = new.chats().await;
    all_rest().await;
    assert!(chats.shown.lock().unwrap().is_empty());

    // What came meanwhile is there once it has the account.
    new.account.complete_takeover().await.unwrap();
    chats.is(&chat, ChatState::Incoming).await;
}

#[tokio::test]
async fn everything_rests_and_goes_on() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    // Alice's phone does not use the server before it knows whether that is
    // all right with Bob. It does when it has his receipt.
    alice.send(&chat, "before").await;
    in_time(&world, || async { bob.says(&chat).await == ["before"] }).await;
    in_time(&world, || has_receipts(&alice, &chat)).await;

    let rests = takes(&world, TENTH, bob.online.resting.rest()).await.0.unwrap();
    assert!(!bob.is_at_work().await);
    let refused = bob.online.with(|_| async { Ok(()) }).await.unwrap_err();
    assert_eq!(refused.code, error::codes::CLOSED);
    // Nothing comes in, and it stays like that also with another network.
    alice.send(&chat, "meanwhile").await;
    in_time(&world, || is_on_the_server(&alice, &chat)).await;
    bob.host.set_network(NetworkState::Cellular);
    for _ in 0..10 {
        world.clock.advance(Duration::from_secs(30));
        all_rest().await;
    }
    let archive = bob.account.state().archive.unwrap();
    assert_eq!(said(&*archive, &chat).await, ["before"]);
    assert!(!bob.is_at_work().await);

    drop(rests);
    in_time(&world, || async { bob.says(&chat).await == ["before", "meanwhile"] }).await;
    bob.shows(Connection::Connected).await;

    // Without a login there is nothing to stop, and a login waits.
    bob.account.log_out(true).await.unwrap();
    let rests = bob.online.resting.rest().await.unwrap();
    world.log_in(&bob.account, BOB).await.unwrap();
    all_rest().await;
    assert!(!bob.is_at_work().await);
    drop(rests);
    bob.shows(Connection::Connected).await;
}

/// iOS ends an app that it suspends in the middle of a write.
#[tokio::test]
async fn everything_rests_before_the_system_suspends_the_app() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    alice.send(&chat, "before").await;
    in_time(&world, || async { bob.says(&chat).await == ["before"] }).await;
    in_time(&world, || has_receipts(&alice, &chat)).await;
    let archive = bob.account.state().archive.unwrap();
    let write = || {
        archive.commit(vec![Mutation::SetRecord {
            module: "dm".to_owned(),
            key: "later/x".to_owned(),
            value: Some(vec![0]),
        }])
    };
    let goes = || bob.host.set_lifecycle(LifecycleState::Background);
    let comes_back = || bob.host.set_lifecycle(LifecycleState::Foreground);
    let rests = || takes(&world, TENTH, bob.online.rest_in_background());

    // Not as long as the app is in front, and who comes back soon finds
    // everything as it was.
    bob.online.rest_in_background().await;
    let before = bob.modules().await.identity;
    goes();
    let soon = async {
        for _ in 0..14 {
            time_goes_by(&world, SECOND).await;
        }
        comes_back();
    };
    tokio::join!(bob.online.rest_in_background(), soon);
    assert!(Arc::ptr_eq(&before, &bob.modules().await.identity));
    write().await.unwrap();

    let call = bob.online.with(|_| pending::<Result<()>>());
    goes();
    let (((), waited), cut_short) = tokio::join!(rests(), call);
    assert!(waited > 15 * SECOND && waited < 25 * SECOND, "{waited:?}");
    assert_eq!(cut_short.unwrap_err().code, error::codes::TIMEOUT);
    let mut written = write();
    alice.send(&chat, "meanwhile").await;
    in_time(&world, || is_on_the_server(&alice, &chat)).await;
    bob.host.set_network(NetworkState::Cellular);
    goes();
    for _ in 0..10 {
        world.clock.advance(Duration::from_secs(30));
        all_rest().await;
    }
    assert!(written.as_mut().now_or_never().is_none());
    // Calls wait for the user to come back.
    assert!(bob.online.present().now_or_never().is_none());
    assert_eq!(said(&*archive, &chat).await, ["before"]);

    comes_back();
    written.await.unwrap();
    in_time(&world, || async { bob.says(&chat).await == ["before", "meanwhile"] }).await;
    bob.shows(Connection::Connected).await;

    // What a migration brings waits as well, and nothing begins before that
    // is over.
    let held = takes(&world, TENTH, bob.online.resting.rest()).await.0.unwrap();
    write().await.unwrap();
    goes();
    rests().await;
    let mut written = write();
    all_rest().await;
    assert!(written.as_mut().now_or_never().is_none());
    comes_back();
    written.await.unwrap();
    assert!(!bob.is_at_work().await);
    drop(held);
    bob.shows(Connection::Connected).await;

    // The time that the system gives the app is up before those seconds are:
    // nobody waits for them any more, also not who comes back.
    bob.online.rest_at_once().await;
    write().await.unwrap();
    goes();
    let mut rests_later = Box::pin(bob.online.rest_in_background());
    assert!(rests_later.as_mut().now_or_never().is_none());
    let ((), waited) = takes(&world, TENTH, bob.online.rest_at_once()).await;
    assert!(waited < 3 * SECOND, "{waited:?}");
    let mut written = write();
    all_rest().await;
    assert!(written.as_mut().now_or_never().is_none());
    assert!(rests_later.as_mut().now_or_never().is_none());
    comes_back();
    rests_later.await;
    written.await.unwrap();
    bob.shows(Connection::Connected).await;

    // Without a login there is nothing to stop. One that comes meanwhile
    // waits.
    bob.account.log_out(true).await.unwrap();
    goes();
    rests().await;
    world.log_in(&bob.account, BOB).await.unwrap();
    all_rest().await;
    assert!(bob.online.present().now_or_never().is_none());
    comes_back();
    bob.shows(Connection::Connected).await;
}

/// What was deleted is in the archive's file until the log is moved there.
#[tokio::test]
async fn an_app_that_is_away_empties_the_log_of_its_archive() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let archive = app.account.state().archive.unwrap();
    let log = app.phone.place("archive").0.join("archive.db-wal");
    let size = || std::fs::metadata(&log).unwrap().len();
    for (network, value) in [(NetworkState::Wifi, 1), (NetworkState::Offline, 2)] {
        app.host.set_lifecycle(LifecycleState::Foreground);
        let written = archive.commit(vec![Mutation::SetRecord {
            module: "dm".to_owned(),
            key: "later/x".to_owned(),
            value: Some(vec![value]),
        }]);
        written.await.unwrap();
        assert!(size() > 0);
        app.host.set_network(network);
        app.host.set_lifecycle(LifecycleState::Background);
        in_time(&world, || ready(size() == 0)).await;
    }
}

/// A byte in the file of an archive that changes, and changes back.
pub(super) struct Spot {
    file: PathBuf,
    at: u64,
}

impl Spot {
    /// One in the last pages of the archive on `phone`, where what came last
    /// stands if it is large enough. No app is open there.
    pub(super) fn at_the_end(phone: &Phone) -> Self {
        let file = phone.place("archive").0.join("archive.db");
        let at = std::fs::metadata(&file).unwrap().len() - 100_000;
        Self { file, at }
    }

    pub(super) fn flip(&self) {
        let options = std::fs::OpenOptions::new().read(true).write(true).open(&self.file);
        let (mut file, mut byte) = (options.unwrap(), [0]);
        file.seek(SeekFrom::Start(self.at)).unwrap();
        file.read_exact(&mut byte).unwrap();
        file.seek(SeekFrom::Start(self.at)).unwrap();
        file.write_all(&[byte[0] ^ 1]).unwrap();
    }
}

/// A page of the archive that the phone has lost takes nothing else down.
/// What stood there is tried again now and then, and gets what has come in
/// the meantime.
#[tokio::test]
async fn chats_that_cannot_be_read_keep_nobody_from_working() {
    let world = World::new();
    let bob = App::set_up(&world, BOB).await;
    let app = App::set_up(&world, ALICE).await;
    let long = Mutation::SetRecord {
        module: "dm".to_owned(),
        key: "later/x".to_owned(),
        value: Some(vec![0; 200_000]),
    };
    app.modules().await.archive.commit(vec![long]).await.unwrap();
    let phone = app.close().await;
    let spot = Spot::at_the_end(&phone);
    spot.flip();

    let app = App::open(&world, phone).await;
    let mut begun = app.next_modules();
    begun.next().await.unwrap();
    app.shows(Connection::Connected).await;
    let cannot_be_read = async || {
        let ask = |modules: Modules| async move {
            modules
                .chats
                .start_chat(request_to_user(UserId::new("@nobody:fake.usir.test")))
                .await
        };
        let refused = app.online.with(ask).await.unwrap_err();
        assert_eq!(refused.code, error::codes::CLOSED);
    };
    cannot_be_read().await;
    app.modules().await.communities.engine().await;
    let mut items = app.login().device.matrix.subscribe();
    let chat = bob.ask(&app).await;
    a_request_comes(&mut items).await;
    for minutes in [1, 2] {
        let (again, wait) = takes(&world, SECOND, begun.next()).await;
        again.unwrap();
        let least = Duration::from_secs(50 * minutes);
        assert!(wait > least && wait < least * 4, "{wait:?}");
        cannot_be_read().await;
    }
    spot.flip();
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    app.chats().await.is(&chat, ChatState::Incoming).await;
}

/// Whoever is to take over what came before could not do so yet when the app
/// ended, or when the modules were made anew.
#[tokio::test]
async fn what_nobody_has_stored_comes_again() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    new.recover(PASSWORD).await;
    let mut asked = Vec::new();
    for email in [BOB, "carol@mail.test"] {
        let mut items = new.login().device.matrix.subscribe();
        let app = App::set_up(&world, email).await;
        let chat = app.ask(&old).await;
        a_request_comes(&mut items).await;
        asked.push((app, chat));
    }

    // The direct chats go by how long the server keeps their messages.
    let changes = async |app: &App, days: u32| {
        let mut begun = app.next_modules();
        begun.next().await.unwrap();
        world.server.set_info(|info| info.retention.dm_days = Some(days));
        takes(&world, SECOND, begun.next()).await.0.unwrap();
    };
    changes(&new, 7).await;
    let phone = new.close().await;
    let new = App::open(&world, phone).await;
    new.shows(Connection::Connected).await;
    changes(&new, 5).await;

    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    new.account.complete_takeover().await.unwrap();
    let shown = new.chats().await;
    for (_, chat) in &asked {
        shown.is(chat, ChatState::Incoming).await;
    }
}

/// The user has set the clock an hour ahead. The server knows better: it says
/// when a message was written, and the phones still connect to each other,
/// whose signals hold for seconds.
#[tokio::test]
async fn a_phone_with_the_wrong_time_is_like_any_other() {
    let world = World::new();
    let clock = PhoneClock::new(Arc::new(world.clock.clone()));
    clock.set_ahead(60);
    let alice = App::set_up_with(Arc::new(clock), &world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    let archive = alice.modules().await.archive;
    for _ in 0..20 {
        let before = world.clock.now();
        alice.send(&chat, "What time is it?").await;
        let messages = archive.messages(&chat, Window::Latest { limit: 1 }).await.unwrap();
        assert!((before..before + SECOND).contains(&messages[0].timestamp));

        // The connection is a real one, and the machine may be busy: the
        // clock goes no faster than the time does.
        while !has_receipts(&alice, &chat).await {
            time_goes_by(&world, TENTH / 20).await;
        }
        let key = Delivery::outgoing_key(&chat, &messages[0].id);
        let status = archive.record(RECORD_MODULE, &key).await.unwrap().unwrap();
        let status: OutgoingStatus = serde_json::from_slice(&status).unwrap();
        if status.paths == [Path::Direct].into() {
            return;
        }
    }
    panic!("the two do not connect");
}

#[tokio::test]
async fn what_the_server_says_about_itself_is_remembered() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let days = |server: Option<OwnServer>| server.map(|server| server.info.retention.dm_days.unwrap());
    let mut says = app.online.server_info().map(days);
    assert_eq!(says.next().await, Some(None));
    world.log_in(&app.account, ALICE).await.unwrap();
    assert_eq!(says.next().await, Some(Some(3)));

    // It says something else, and this phone asks again a few minutes later.
    app.shows(Connection::Connected).await;
    world.server.set_info(|info| info.retention.dm_days = Some(7));
    let (said, wait) = takes(&world, SECOND, says.next()).await;
    assert_eq!(said, Some(Some(7)));
    assert!(
        wait > Duration::from_secs(4 * 60) && wait < Duration::from_secs(10 * 60),
        "{wait:?}"
    );

    // Without the server, and after the login: all of it is one state.
    let (phone, end) = tokio::join!(app.close(), says.next());
    assert_eq!(end, None);
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    let mut says = app.online.server_info().map(days);
    assert_eq!(says.next().await, Some(Some(7)));
    app.shows(Connection::ServerUnreachable).await;
    app.account.log_out(true).await.unwrap();
    all_rest().await;
    assert_eq!(says.next().now_or_never(), None);
    app.account.log_out(false).await.unwrap();
    assert_eq!(says.next().await, Some(None));
}

#[tokio::test]
async fn the_server_is_asked_again_as_soon_when_the_user_changes_the_clock() {
    for minutes_ahead in [24 * 60, -24 * 60] {
        let world = World::new();
        let clock = PhoneClock::new(Arc::new(world.clock.clone()));
        let app = App::with_clock(Phone::new(&world), Arc::new(clock.clone())).await;
        world.log_in(&app.account, ALICE).await.unwrap();
        let days = |server: Option<OwnServer>| ready(server.and_then(|server| server.info.retention.dm_days));
        let mut says = app.online.server_info().filter_map(days).boxed();
        assert_eq!(says.next().await, Some(3));

        app.shows(Connection::Connected).await;
        clock.set_ahead(minutes_ahead);
        world.server.set_info(|info| info.retention.dm_days = Some(7));
        let (said, wait) = takes(&world, SECOND, says.next()).await;
        assert_eq!(said, Some(7));
        let some_minutes = Duration::from_secs(4 * 60)..Duration::from_secs(10 * 60);
        assert!(some_minutes.contains(&wait), "{minutes_ahead}: {wait:?}");
    }
}
