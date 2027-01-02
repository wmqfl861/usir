// SPDX-License-Identifier: AGPL-3.0-only

mod backups;
mod breaking_off;
mod channels;
mod communities;
mod contacts;
mod decisions;
mod devices;
mod importing;
mod key_backup;
mod logging_in_again;
mod mending;
mod modules;
mod moving;
mod notices;
mod own_data;
mod profile;
mod quiet;
mod repairing;
mod replacing;
mod reset;
mod restoring;
mod returns;
mod security;
mod settings;
mod standing;
mod storage;
mod verifying;
mod walking;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use serde_json::json;
use usir_testkit::platform::SeededRng;
use usir_types::archive::codes::{BUSY, STORAGE_FULL};
use usir_types::matrix::SyncItem;
use usir_types::{Clock, DeviceId, ErrorKind, LifecycleState, NetworkState, UserId, UsirError};

use super::*;
use crate::account::{Login, Phase, Reason};
use crate::test_phone::{ALICE, Phone, World, code_for, delete_unheard, eventually, in_time, no_credential, stands};
use modules::{SECOND, takes};

/// The app on a phone while it is open.
struct App {
    phone: Phone,
    account: Account,
    host: Host,
    online: Online,
}

impl App {
    async fn open(world: &World, phone: Phone) -> Self {
        Self::with_clock(phone, Arc::new(world.clock.clone())).await
    }

    /// The same on a phone that has `clock`.
    async fn with_clock(phone: Phone, clock: Arc<dyn Clock>) -> Self {
        Self::open_with(phone, clock, SeededRng::new(1)).await
    }

    /// The same with random numbers of its own. Two apps with the same ones
    /// call two messages that are written at the same moment the same.
    async fn open_with(phone: Phone, clock: Arc<dyn Clock>, rng: SeededRng) -> Self {
        let account = phone.open().await;
        let host = Host::new(LifecycleState::Foreground, NetworkState::Wifi);
        let online = Online::start(&account, &host, clock, Arc::new(rng));
        Self {
            phone,
            account,
            host,
            online,
        }
    }

    /// The app on a phone of Alice, connected.
    async fn of_alice(world: &World) -> Self {
        let app = Self::open(world, Phone::new(world)).await;
        world.log_in(&app.account, ALICE).await.unwrap();
        app.shows(Connection::Connected).await;
        app.chats_are_set_up(world).await;
        app
    }

    /// Waits until the direct chats have their push rule on the server. When
    /// it is away before that they try again and again.
    async fn chats_are_set_up(&self, world: &World) {
        let user = self.login().device.matrix.session().unwrap().user_id;
        eventually(|| !world.server.matrix().push_rules_of(&user).is_empty()).await;
    }

    async fn close(self) -> Phone {
        drop(self.online);
        self.phone.close(self.account).await;
        self.phone
    }

    #[track_caller]
    fn shows(&self, connection: Connection) -> impl Future<Output = ()> {
        let shown = self.online.connection();
        eventually(move || *shown.borrow() == connection)
    }

    fn login(&self) -> Login {
        self.account.state().login.unwrap()
    }
}

/// What this device gets from its syncs, of which the test starts none.
struct Inbox {
    items: Mutex<BoxStream<'static, SyncItem>>,
    login: Login,
}

impl Inbox {
    fn of(app: &App) -> Self {
        let login = app.login();
        Self {
            items: Mutex::new(login.device.matrix.subscribe()),
            login,
        }
    }

    /// Something for this device arrives at the server.
    fn send(&self, world: &World, body: &str) {
        let (service, user) = (UserId::new("@service:fake.usir.test"), self.user());
        let kind = usir_types::matrix::PLAIN_TO_DEVICE_TYPES[0];
        let sent = world.server.matrix().send_plain_to_device(
            &service,
            &user,
            Some(&self.login.device_id),
            kind,
            json!({ "body": body }),
        );
        sent.unwrap();
    }

    fn user(&self) -> UserId {
        self.login.device.matrix.session().unwrap().user_id
    }

    /// What has come since the last look.
    fn take(&self) -> Vec<String> {
        let mut items = self.items.lock().unwrap();
        let mut bodies = Vec::new();
        while let Some(Some(item)) = items.next().now_or_never() {
            if let SyncItem::ToDevice(event) = item {
                bodies.push(event.content["body"].as_str().unwrap().to_owned());
            }
        }
        bodies
    }

    #[track_caller]
    fn gets<'a>(&'a self, body: &'a str) -> impl Future<Output = ()> + 'a {
        eventually(move || self.take() == [body])
    }
}

/// Until everything that has something to do has done it.
async fn all_rest() {
    for _ in 0..1000 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn whoever_is_logged_in_is_kept_in_touch() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    all_rest().await;
    app.shows(Connection::Idle).await;

    for _ in 0..2 {
        world.log_in(&app.account, ALICE).await.unwrap();
        app.shows(Connection::Connected).await;
        let inbox = Inbox::of(&app);
        for body in ["one", "two"] {
            inbox.send(&world, body);
            inbox.gets(body).await;
        }
        // Nothing comes for longer than the server waits, and somebody else
        // ends a sync.
        let mut shown = app.online.connection();
        shown.mark_unchanged();
        for _ in 0..3 {
            eventually(|| world.clock.pending_sleeps() == 1).await;
            world.clock.advance(Duration::from_secs(30));
        }
        eventually(|| world.clock.pending_sleeps() == 1).await;
        inbox.login.device.matrix.interrupt_sync();
        all_rest().await;
        inbox.send(&world, "three");
        inbox.gets("three").await;
        assert_eq!(*shown.borrow(), Connection::Connected);
        assert!(!shown.has_changed().unwrap());

        app.account.log_out(true).await.unwrap();
        app.shows(Connection::Idle).await;
        eventually(|| world.clock.pending_sleeps() == 0).await;
    }

    // An app that opens with a login goes on with that.
    world.log_in(&app.account, ALICE).await.unwrap();
    app.shows(Connection::Connected).await;
    let phone = app.close().await;
    let app = App::open(&world, phone).await;
    assert_eq!(*app.online.connection().borrow(), Connection::Connecting);
    app.shows(Connection::Connected).await;
    let inbox = Inbox::of(&app);
    inbox.send(&world, "four");
    inbox.gets("four").await;
}

#[tokio::test]
async fn nothing_is_asked_in_the_background_or_without_a_network() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let inbox = Inbox::of(&app);
    let away = || app.host.set_lifecycle(LifecycleState::Background);
    let back = || app.host.set_lifecycle(LifecycleState::Foreground);
    let offline = || app.host.set_network(NetworkState::Offline);
    let online = || app.host.set_network(NetworkState::Cellular);
    let steps: [[&dyn Fn(); 2]; 2] = [[&away, &back], [&offline, &online]];
    for ([goes, comes], shown) in steps.into_iter().zip([Connection::Connecting, Connection::NoNetwork]) {
        eventually(|| world.clock.pending_sleeps() == 1).await;
        goes();
        app.shows(shown).await;
        // In the background it tidies up later.
        let sleeps = usize::from(shown == Connection::Connecting);
        eventually(|| world.clock.pending_sleeps() == sleeps).await;
        inbox.send(&world, "meanwhile");
        world.clock.advance(Duration::from_secs(3600));
        all_rest().await;
        assert_eq!(inbox.take(), [""; 0]);
        assert_eq!(*app.online.connection().borrow(), shown);
        comes();
        inbox.gets("meanwhile").await;
        app.shows(Connection::Connected).await;
    }

    // Both at once: it is not enough when one of them is back.
    away();
    offline();
    app.shows(Connection::NoNetwork).await;
    back();
    all_rest().await;
    app.shows(Connection::NoNetwork).await;
    online();
    app.shows(Connection::Connected).await;
}

/// The phone has lost its date, and the user sets it right.
#[tokio::test]
async fn a_wrong_date_shows_until_it_is_right() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    app.shows(Connection::Connected).await;
    for (is_reachable, is_wrong, expected) in [
        (true, true, Connection::WrongDate),
        (false, true, Connection::ServerUnreachable),
        (true, true, Connection::WrongDate),
        (true, false, Connection::Connected),
    ] {
        world.server.set_reachable(is_reachable);
        world.server.set_wrong_date(is_wrong);
        takes(&world, SECOND, app.shows(expected)).await;
    }
}

/// The phone has no space left, and the user makes some.
#[tokio::test]
async fn a_full_phone_asks_for_nothing_until_it_has_space() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let inbox = Inbox::of(&app);
    let (clock, server) = (&world.clock, world.server.matrix());
    let device = app.login().device_id;
    let fails = |kind, code| server.fail_syncs(&device, Some(UsirError::new(kind, code, "a store of the phone")));
    let is_full = || fails(ErrorKind::Conflict, STORAGE_FULL);
    let goes_on = || server.fail_syncs(&device, None);
    // It tries again and again, and shows this all the time.
    let keeps_showing = async |connection, within| {
        for _ in 0..10 {
            eventually(|| clock.pending_sleeps() == 1).await;
            let wait = clock.next_deadline().unwrap().saturating_duration_since(clock.now());
            assert!(wait <= within, "{wait:?}");
            clock.advance_to_next();
            all_rest().await;
            assert_eq!(*app.online.connection().borrow(), connection);
        }
    };

    // It has asked already, and gets the answer.
    eventually(|| clock.pending_sleeps() == 1).await;
    is_full();
    inbox.send(&world, "one");
    inbox.gets("one").await;
    app.shows(Connection::StorageFull).await;
    inbox.send(&world, "two");
    // The user may be making room right now.
    keeps_showing(Connection::StorageFull, Duration::from_secs(4)).await;
    assert_eq!(inbox.take(), [""; 0]);

    // Somebody who waits for a sync hears why none comes.
    let refused = super::restoring::connected(app.online.connection()).await.unwrap_err();
    assert_eq!(refused.code, STORAGE_FULL);

    goes_on();
    clock.advance_to_next();
    inbox.gets("two").await;
    app.shows(Connection::Connected).await;

    // In the background it has nothing to say, and back in front it looks at
    // once.
    is_full();
    app.host.set_lifecycle(LifecycleState::Background);
    app.shows(Connection::Connecting).await;
    app.host.set_lifecycle(LifecycleState::Foreground);
    app.shows(Connection::StorageFull).await;

    // Another process at the stores is no silent server.
    fails(ErrorKind::Unavailable, BUSY);
    clock.advance_to_next();
    app.shows(Connection::Connecting).await;
    keeps_showing(Connection::Connecting, Duration::from_secs(30)).await;
    goes_on();
    clock.advance_to_next();
    app.shows(Connection::Connected).await;
}

#[tokio::test]
async fn a_server_that_does_not_answer_is_asked_again() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let inbox = Inbox::of(&app);
    let clock = &world.clock;
    let wait = || clock.next_deadline().unwrap().saturating_duration_since(clock.now());
    let goes_by = |seconds| clock.advance(Duration::from_secs(seconds));

    eventually(|| clock.pending_sleeps() == 1).await;
    world.server.set_reachable(false);
    goes_by(30);
    // At once, and then less and less often.
    app.shows(Connection::ServerUnreachable).await;
    for longest in [2, 4, 8, 16, 30, 30, 30] {
        eventually(|| clock.pending_sleeps() == 1).await;
        let longest = Duration::from_secs(longest);
        assert!(
            wait() >= longest / 2 && wait() <= longest,
            "{:?} of {longest:?}",
            wait()
        );
        clock.advance_to_next();
        all_rest().await;
        app.shows(Connection::ServerUnreachable).await;
    }

    // Another network may be better.
    app.host.set_network(NetworkState::Cellular);
    eventually(|| clock.pending_sleeps() == 1 && wait() <= Duration::from_secs(1)).await;
    app.shows(Connection::ServerUnreachable).await;
    inbox.send(&world, "at last");
    world.server.set_reachable(true);
    clock.advance_to_next();
    inbox.gets("at last").await;
    app.shows(Connection::Connected).await;

    // A connection that breaks is made again at once, unless that happens
    // time and again.
    eventually(|| clock.pending_sleeps() == 1).await;
    goes_by(30);
    eventually(|| clock.pending_sleeps() == 1).await;
    world.server.lose_next_answer();
    goes_by(29);
    inbox.send(&world, "one");
    inbox.gets("one").await;
    app.shows(Connection::Connected).await;
    eventually(|| clock.pending_sleeps() == 1 && wait() == Duration::from_secs(30)).await;
    world.server.lose_next_answer();
    inbox.send(&world, "two");
    app.shows(Connection::Connecting).await;
    eventually(|| clock.pending_sleeps() == 1).await;
    assert!(wait() >= Duration::from_secs(1) && wait() <= Duration::from_secs(2));
    assert_eq!(inbox.take(), [""; 0]);
    clock.advance_to_next();
    inbox.gets("two").await;
    app.shows(Connection::Connected).await;
}

#[tokio::test]
async fn a_phone_that_takes_the_account_over_is_noticed() {
    let world = World::new();
    let old = App::of_alice(&world).await;
    let sees = |phone: Option<DeviceId>| {
        let account = old.account.clone();
        eventually(move || account.state().new_phone.map(|phone| phone.device_id) == phone)
    };
    sees(None).await;

    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    sees(Some(new.login().device_id)).await;
    // The new one is not told of itself.
    assert_eq!(new.account.state().new_phone, None);

    // The user gives it up there.
    new.account.log_out(false).await.unwrap();
    sees(None).await;

    // Another one, which is closed for too long.
    world.log_in(&new.account, ALICE).await.unwrap();
    sees(Some(new.login().device_id)).await;
    let phone = new.close().await;
    for _ in 0..25 {
        eventually(|| world.clock.pending_sleeps() == 1).await;
        world.clock.advance(Duration::from_secs(30));
    }
    sees(None).await;

    // And one that gets the account.
    let new = App::open(&world, phone).await;
    eventually(|| stands(&new.account).0 == Phase::SignedOut).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    sees(Some(new.login().device_id)).await;
    new.account.complete_takeover().await.unwrap();
    old.shows(Connection::Idle).await;
    assert_eq!(stands(&old.account), (Phase::ReadOnly, Some(Reason::DeviceGone)));
    sees(None).await;
    new.shows(Connection::Connected).await;
    assert_eq!(new.account.state().new_phone, None);
}

/// The server logs the phone out before it answers, and the answer gets lost:
/// the sync is the first to hear of it.
#[tokio::test]
async fn an_account_that_the_user_deletes_is_not_taken_for_lost() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let heard = Arc::new(Mutex::new(Vec::new()));
    let mut states = app.account.states();
    tokio::spawn({
        let heard = heard.clone();
        async move {
            while states.changed().await.is_ok() {
                heard.lock().unwrap().push(states.borrow_and_update().reason);
            }
        }
    });

    let logins = app.phone.logins(&app.account);
    let reauth = logins.delete_account(true).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    // The one to the code arrives.
    world.server.lose_answer_after(1);
    let deletion = tokio::spawn(async move { reauth.verify_code(&code, None).await });
    let clock = &world.clock;
    let asks_again = || clock.next_deadline() == Some(clock.now().saturating_add(Duration::from_secs(1)));
    eventually(asks_again).await;
    all_rest().await;
    assert_eq!(stands(&app.account), (Phase::SignedIn, None));
    clock.advance_to_next();
    deletion.await.unwrap().unwrap();
    app.shows(Connection::Idle).await;
    all_rest().await;
    assert_eq!(stands(&app.account), (Phase::ReadOnly, Some(Reason::AccountDeleted)));
    assert_eq!(*heard.lock().unwrap(), [Some(Reason::AccountDeleted)]);
}

/// Nobody heard whether the server has done it, until the syncs go on.
#[tokio::test]
async fn a_deletion_that_nobody_answered_comes_to_an_end() {
    for keep in [false, true] {
        let world = World::new();
        let app = App::of_alice(&world).await;
        let logins = app.phone.logins(&app.account);
        let reauth = logins.delete_account(keep).await.unwrap().unwrap();
        let code = code_for(&world, &reauth).await;
        // Only the sync is at work.
        eventually(|| world.clock.pending_sleeps() == 1).await;
        delete_unheard(&world, 1, reauth.verify_code(&code, None)).await;
        app.shows(Connection::Idle).await;
        let phase = if keep { Phase::ReadOnly } else { Phase::SignedOut };
        assert_eq!(stands(&app.account), (phase, Some(Reason::AccountDeleted)));
    }

    // It has not.
    let world = World::new();
    let app = App::of_alice(&world).await;
    eventually(|| world.clock.pending_sleeps() == 1).await;
    let before = app.phone.written();
    world.server.set_reachable(false);
    let failed = in_time(&world, app.account.delete(&no_credential(), false)).await;
    failed.unwrap_err();
    world.server.set_reachable(true);
    let is_open = || app.phone.written() != before;
    assert!(is_open());
    for _ in 0..12 {
        assert_eq!(stands(&app.account), (Phase::SignedIn, None));
        eventually(|| world.clock.pending_sleeps() == 1).await;
        world.clock.advance(Duration::from_secs(30));
    }
    eventually(|| !is_open()).await;
    assert_eq!(stands(&app.account), (Phase::SignedIn, None));
}

#[tokio::test]
async fn closing_the_app_ends_everything() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    eventually(|| world.clock.pending_sleeps() == 1).await;
    let phone = app.close().await;
    assert_eq!(world.clock.pending_sleeps(), 0);

    // While the server does not answer, too, and in the background.
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    app.shows(Connection::ServerUnreachable).await;
    let phone = app.close().await;
    let app = App::open(&world, phone).await;
    app.host.set_lifecycle(LifecycleState::Background);
    all_rest().await;
    app.close().await;
}
