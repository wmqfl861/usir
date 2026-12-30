// SPDX-License-Identifier: AGPL-3.0-only

//! The account goes from one phone to another, face to face.

use futures::future::join;
use usir_dm::engine::ChatState;
use usir_security::backup::import::Imported;
use usir_security::links::{Link, MigrationCode, Site};
use usir_security::migration::{Migration, Rest, Stage, State, codes};
use usir_security::provider::SetUp;
use usir_testkit::transport::FakeLocalNetwork;
use usir_types::error::codes as client_codes;
use usir_types::{Archive, ErrorKind, Result, UsirError};

use super::backups::with_a_key;
use super::importing::{count, many_messages, pictures, put_pictures};
use super::modules::{SECOND, TENTH, in_time, start_chat, takes, time_goes_by};
use super::profile::picture;
use super::*;
use crate::test_phone::{BOB, code_for};

/// How long the old phone waits before it asks the server again.
const TEN_SECONDS: Duration = Duration::from_secs(10);

/// The local network that both phones are in.
pub(super) fn nearby(world: &World) -> FakeLocalNetwork {
    FakeLocalNetwork::new(Arc::new(world.clock.clone()), Arc::new(SeededRng::new(7)))
}

impl App {
    /// This is the new phone, which waits for the old one.
    async fn receives(&self, network: &FakeLocalNetwork) -> Result<Moving> {
        let connector = Arc::new(network.connector());
        self.online.receive_from_old_phone(connector).await.map(Moving::of)
    }

    /// This is the old phone, which has scanned `code`.
    async fn sends(&self, network: &FakeLocalNetwork, code: MigrationCode) -> Result<Moving> {
        let connector = Arc::new(network.connector());
        self.online.send_to_new_phone(connector, code).await.map(Moving::of)
    }

    /// Waits until nobody wants this phone to rest any more.
    async fn may_go_on(&self) {
        let mut wanted = self.online.resting.wanted();
        wanted.wait_for(|wanted| *wanted == 0).await.unwrap();
    }

    /// Why this is not the phone to receive anything.
    async fn receives_nothing(&self) -> UsirError {
        let connector = Arc::new(FakeLocalNetwork::new(self.online.clock.clone(), self.online.rng.clone()).connector());
        let refused = self.online.receive_from_old_phone(connector).await;
        refused.expect_err("it waits for the old phone")
    }

    /// Why this phone sends nothing to the one that shows `code`.
    async fn sends_nothing(&self, network: &FakeLocalNetwork, code: &MigrationCode) -> UsirError {
        let refusal = self.online.check_new_phone(code).await.unwrap_err();
        let connector = Arc::new(network.connector());
        let refused = self.online.send_to_new_phone(connector, code.clone()).await;
        assert_eq!(refused.expect_err("it sends something").code, refusal.code);
        refusal
    }
}

/// One end of a migration, and everything that its page has shown.
struct Moving {
    migration: Migration,
    states: BoxStream<'static, State>,
    seen: Vec<State>,
}

impl Moving {
    fn of(migration: Migration) -> Self {
        let states = migration.states();
        Self {
            migration,
            states,
            seen: Vec::new(),
        }
    }

    /// Waits for the next state that `pick` takes.
    async fn until<T>(&mut self, pick: impl Fn(&State) -> Option<T>) -> T {
        match self.may_get_to(pick).await {
            Ok(picked) => picked,
            Err(error) => panic!("it ended after {:?}: {error:?}", self.seen),
        }
    }

    /// The same, or says why it has ended before that.
    async fn may_get_to<T>(&mut self, pick: impl Fn(&State) -> Option<T>) -> Result<T> {
        while let Some(state) = self.states.next().await {
            let picked = pick(&state);
            self.seen.push(state.clone());
            match (picked, state) {
                (Some(picked), _) => return Ok(picked),
                (None, State::Failed { error }) => return Err(error),
                (None, _) => {}
            }
        }
        panic!("nobody said that it ended after {:?}", self.seen);
    }

    async fn code(&mut self) -> Result<MigrationCode> {
        let link = self.may_get_to(|state| match state {
            State::ShowCode { link, .. } => Some(link.clone()),
            _ => None,
        });
        match Site::OFFICIAL.parse(&link.await?) {
            Ok(Link::Migration(code)) => Ok(code),
            other => panic!("{other:?}"),
        }
    }

    /// Waits until messages are on their way.
    async fn is_halfway(&mut self) {
        self.gets_to(Stage::Messages).await;
    }

    /// Waits until it is that far. Gives how many bytes are done by then, and
    /// about how many there are when that is known.
    async fn gets_to(&mut self, stage: Stage) -> (u64, Option<u64>) {
        self.until(|state| match state {
            State::Transferring {
                done,
                total,
                stage: now,
            } => (*now == stage).then_some((*done, *total)),
            _ => None,
        })
        .await
    }

    async fn ends(&mut self) -> Result<Imported> {
        self.until(|state| match state {
            State::Done { imported } => Some(Ok(*imported)),
            State::Failed { error } => Some(Err(error.clone())),
            _ => None,
        })
        .await
    }

    /// It breaks off. Gives what this phone says about that.
    async fn is_interrupted(&mut self) -> String {
        let error = self.ends().await.unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Network, codes::INTERRUPTED)
        );
        error.message
    }
}

/// `old` sends everything to `new`: both ends, once the user has typed the
/// digits, which a key identity does not need.
async fn begin(network: &FakeLocalNetwork, old: &App, new: &App) -> [Moving; 2] {
    may_begin(network, old, new).await.unwrap()
}

/// The same, where something may be in the way.
async fn may_begin(network: &FakeLocalNetwork, old: &App, new: &App) -> Result<[Moving; 2]> {
    let mut receiving = new.receives(network).await?;
    let mut sending = old.sends(network, receiving.code().await?).await?;
    let user = old.account.state().account.unwrap();
    if !user.is_key_identity() {
        let digits = sending.may_get_to(|state| match state {
            State::ShowDigits { digits } => Some(digits.clone()),
            _ => None,
        });
        let digits = digits.await?;
        let asks = |state: &State| matches!(state, State::EnterDigits).then_some(());
        receiving.may_get_to(asks).await?;
        assert!(receiving.migration.enter_digits(&digits).unwrap());
    }
    Ok([sending, receiving])
}

/// `old` sends everything to `new`, and something may be in the way: what the
/// old phone and the new one say in the end.
pub(super) async fn may_move(network: &FakeLocalNetwork, old: &App, new: &App) -> Result<[Result<Imported>; 2]> {
    let [mut sending, mut receiving] = may_begin(network, old, new).await?;
    let (sent, received) = join(sending.ends(), receiving.ends()).await;
    Ok([sent, received])
}

/// The same up to the end: what has come over.
async fn everything_moves(world: &World, network: &FakeLocalNetwork, old: &App, new: &App) -> Imported {
    let [mut sending, mut receiving] = begin(network, old, new).await;
    let (sent, received) = takes(world, TENTH, join(sending.ends(), receiving.ends())).await.0;
    assert_eq!(sent, received);
    received.unwrap()
}

/// Alice's old phone with many messages, and a new one.
async fn with_many_messages(world: &World) -> [App; 2] {
    let old = App::set_up(world, ALICE).await;
    old.its_archive().commit(many_messages().1).await.unwrap();
    [old, App::on_a_new_phone(world, ALICE).await]
}

/// The new phone goes on where the old one stopped, which it does without a
/// gap: that one takes part in nothing any more.
#[tokio::test]
async fn the_new_phone_goes_on_for_the_old_one() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&old, &bob).await;
    old.send(&chat, "one").await;
    in_time(&world, || async { bob.says(&chat).await == ["one"] }).await;
    bob.send(&chat, "two").await;
    in_time(&world, || async { old.says(&chat).await == ["one", "two"] }).await;
    // This one cannot go out yet.
    let user = bob.login().device.matrix.session().unwrap().user_id;
    bob.host.set_network(NetworkState::Offline);
    bob.shows(Connection::NoNetwork).await;
    world.server.matrix().set_server_answers(&user, false);
    old.send(&chat, "three").await;

    let network = nearby(&world);
    let new = App::on_a_new_phone(&world, ALICE).await;
    let before = new.modules().await.identity;
    let imported = everything_moves(&world, &network, &old, &new).await;
    let messages = count(&*old.its_archive(), &chat).await as u64;
    assert_eq!((imported.conversations, imported.messages), (1, messages));
    assert_eq!((imported.unsent, imported.left_out), (0, 0));

    // Others work for the account on the new phone now, and have it all.
    new.shows(Connection::Connected).await;
    assert!(!Arc::ptr_eq(&before, &new.modules().await.identity));
    assert_eq!(new.says(&chat).await, ["one", "two", "three"]);
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    // The old one waits for as long as the user does.
    for _ in 0..20 {
        time_goes_by(&world, Duration::from_secs(30)).await;
    }
    assert_eq!(stands(&old.account), (Phase::SignedIn, None));
    assert!(!old.is_at_work().await);
    new.account.complete_takeover().await.unwrap();
    let is_out = || async { stands(&old.account) == (Phase::ReadOnly, Some(Reason::DeviceGone)) };
    in_time(&world, is_out).await;
    all_rest().await;
    let wanted = *old.online.resting.wanted().borrow();
    assert_eq!(wanted, 0, "the next login does not wait");

    new.has_set_up(SetUp::Ready).await;
    new.chats().await.is(&chat, ChatState::Active).await;
    world.server.matrix().set_server_answers(&user, true);
    bob.host.set_network(NetworkState::Wifi);
    in_time(&world, || async { bob.says(&chat).await == ["one", "two", "three"] }).await;
    bob.send(&chat, "four").await;
    in_time(&world, || async { new.says(&chat).await.last().unwrap() == "four" }).await;
}

/// Both phones have the seed, so they know each other without the user.
#[tokio::test]
async fn a_key_identity_moves_without_digits() {
    let world = World::new();
    let old = with_a_key(&world).await;
    let (channel, messages) = many_messages();
    old.its_archive().commit(messages[..10].to_vec()).await.unwrap();
    let new = App::open(&world, Phone::new(&world)).await;
    new.logs_in_with_the_key(&world).await;
    let imported = everything_moves(&world, &nearby(&world), &old, &new).await;
    assert_eq!((imported.conversations, imported.messages), (1, 9));
    assert_eq!(count(&*new.its_archive(), &channel).await, 9);
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::Ready).await;
    let own = new.login().device.crypto.own_cross_signing().await.unwrap();
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
}

/// How the new phone does not get the account after all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    /// The user changes their mind there,
    LogsOut,
    /// or takes yet another phone,
    TakesAnother,
    /// or logs it out on the old one, which works while everything rests:
    /// also when a server goes on saying that it is taking the account over.
    IsRemoved,
}

#[tokio::test]
async fn the_old_phone_goes_on_when_the_new_one_does_not_get_the_account() {
    for ends in [Ends::LogsOut, Ends::TakesAnother, Ends::IsRemoved] {
        let world = World::new();
        let old = App::set_up(&world, ALICE).await;
        let new = App::on_a_new_phone(&world, ALICE).await;
        everything_moves(&world, &nearby(&world), &old, &new).await;
        assert!(!old.is_at_work().await);
        let mut another = None;
        match ends {
            Ends::LogsOut => new.account.log_out(false).await.unwrap(),
            Ends::TakesAnother => {
                new.account.log_out(false).await.unwrap();
                another = Some(App::on_a_new_phone(&world, ALICE).await);
            }
            Ends::IsRemoved => {
                let logins = old.phone.logins(&old.account);
                let removal = logins.remove_device(&new.login().device_id).await;
                let reauth = removal.unwrap().unwrap();
                let code = code_for(&world, &reauth).await;
                reauth.verify_code(&code, None).await.unwrap();
                assert!(!old.is_at_work().await);
            }
        }
        // Without another one it looks twice: the new phone could have the
        // account by now, and the server be about to say so.
        let ((), wait) = takes(&world, SECOND, old.may_go_on()).await;
        let expected = match ends {
            Ends::TakesAnother => 8..=12,
            _ => 18..=22,
        };
        assert!(expected.contains(&wait.as_secs()), "{ends:?}: {wait:?}");
        old.shows(Connection::Connected).await;
        assert!(old.is_at_work().await);
        assert_eq!(stands(&old.account), (Phase::SignedIn, None));
        drop(another);
    }
}

/// The new phone still takes the account over when the server has said once,
/// however often, that it does not.
#[tokio::test]
async fn the_old_phone_looks_twice_in_a_row() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    let new = App::on_a_new_phone(&world, ALICE).await;
    everything_moves(&world, &nearby(&world), &old, &new).await;
    all_rest().await;
    for hidden in [true, false, true, false, true] {
        world.server.hide_takeovers(hidden);
        time_goes_by(&world, TEN_SECONDS).await;
        assert!(!old.is_at_work().await);
    }
    time_goes_by(&world, TEN_SECONDS).await;
    old.shows(Connection::Connected).await;
    assert!(old.is_at_work().await);
}

/// Nobody looks at the app, or nobody would answer. It asks once it is back.
#[tokio::test]
async fn an_old_phone_that_is_away_asks_nobody() {
    for in_background in [true, false] {
        let world = World::new();
        let old = App::set_up(&world, ALICE).await;
        let new = App::on_a_new_phone(&world, ALICE).await;
        everything_moves(&world, &nearby(&world), &old, &new).await;
        if in_background {
            old.host.set_lifecycle(LifecycleState::Background);
            takes(&world, SECOND, old.online.rest_in_background()).await;
        } else {
            old.host.set_network(NetworkState::Offline);
        }
        new.account.log_out(false).await.unwrap();
        new.close().await;
        for _ in 0..10 {
            time_goes_by(&world, Duration::from_secs(30)).await;
        }
        all_rest().await;
        assert_eq!(world.clock.pending_sleeps(), 0);
        old.host.set_lifecycle(LifecycleState::Foreground);
        old.host.set_network(NetworkState::Wifi);
        assert!(!old.is_at_work().await);
        let ((), wait) = takes(&world, SECOND, old.may_go_on()).await;
        assert!(wait <= Duration::from_secs(12), "{wait:?}");
        old.shows(Connection::Connected).await;
    }
}

/// Both go on as before, and the next time takes what is missing.
#[tokio::test]
async fn what_breaks_off_begins_anew() {
    let world = World::new();
    let [old, new] = with_many_messages(&world).await;
    let channel = many_messages().0;
    let network = nearby(&world);
    let [mut sending, mut receiving] = begin(&network, &old, &new).await;
    takes(&world, TENTH, receiving.is_halfway()).await;
    assert!(!old.is_at_work().await && !new.is_at_work().await);
    let writes = |app: &App| app.online.resting.writing().try_lock().is_err();
    assert!(writes(&new) && !writes(&old));
    network.links()[0].disconnect();
    let both = join(sending.is_interrupted(), receiving.is_interrupted());
    takes(&world, TENTH, both).await;
    for app in [&old, &new] {
        app.shows(Connection::Connected).await;
        assert!(app.is_at_work().await);
    }
    let there = count(&*new.its_archive(), &channel).await;
    assert!(there < 5_000, "{there}");

    let imported = everything_moves(&world, &network, &old, &new).await;
    assert_eq!(imported.messages, 5_000);
    assert_eq!(count(&*new.its_archive(), &channel).await, 5_000);
}

/// The messages are there then, and the next time brings only the pictures
/// that are missing.
#[tokio::test]
async fn pictures_that_came_over_do_not_come_again() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    let (channel, messages) = many_messages();
    old.its_archive().commit(messages[..50].to_vec()).await.unwrap();
    put_pictures(&*old.its_archive(), &channel, 5).await;
    let new = App::on_a_new_phone(&world, ALICE).await;
    let network = nearby(&world);
    let [mut sending, mut receiving] = begin(&network, &old, &new).await;
    let (from, total) = takes(&world, TENTH, receiving.gets_to(Stage::Files)).await.0;
    assert!(total.unwrap() > 5 << 20 && total.unwrap() < 6 << 20, "{total:?}");
    let some_came = receiving.until(|state| match state {
        State::Transferring { done, .. } => (done - from > 2 << 20).then_some(()),
        _ => None,
    });
    takes(&world, TENTH, some_came).await;
    network.links()[0].disconnect();
    let both = join(sending.is_interrupted(), receiving.is_interrupted());
    takes(&world, TENTH, both).await;
    for app in [&old, &new] {
        app.shows(Connection::Connected).await;
    }
    assert_eq!(count(&*new.its_archive(), &channel).await, 49);
    let there = pictures(&*new.its_archive(), &channel).await.len();
    assert!((1..5).contains(&there), "{there}");

    let [mut sending, mut receiving] = begin(&network, &old, &new).await;
    let (_, total) = takes(&world, TENTH, receiving.gets_to(Stage::Files)).await.0;
    let missing = 5 - there as u64;
    let expected = (missing << 20)..((missing + 1) << 20);
    assert!(expected.contains(&total.unwrap()), "{there}: {total:?}");
    let (sent, received) = takes(&world, TENTH, join(sending.ends(), receiving.ends())).await.0;
    assert_eq!(sent, received);
    let imported = received.unwrap();
    assert_eq!((imported.messages, imported.files, imported.left_out), (49, 5, 0));
    assert_eq!(pictures(&*new.its_archive(), &channel).await.len(), 5);
}

/// The server keeps the picture of the account until the app gives it up.
#[tokio::test]
async fn the_new_phone_gives_up_the_picture_of_the_old_one() {
    let world = World::new();
    let dir = tempfile::tempdir().unwrap();
    let old = App::set_up(&world, ALICE).await;
    let first = old.takes_picture(&picture(&dir, 1)).await;
    old.others_see_picture(Some(&first)).await;
    let new = App::on_a_new_phone(&world, ALICE).await;
    everything_moves(&world, &nearby(&world), &old, &new).await;
    new.account.complete_takeover().await.unwrap();
    new.others_see_picture(Some(&first)).await;
    let server = world.server.matrix();
    assert!(server.file_at(&first).is_some());

    let next = new.takes_picture(&picture(&dir, 2)).await;
    new.others_see_picture(Some(&next)).await;
    assert_eq!(server.file_at(&first), None);
}

/// The app on the new phone closes before the user goes on with it. The old
/// one still rests for that time.
#[tokio::test]
async fn everything_moves_once_more() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    old.its_archive()
        .commit(many_messages().1[..10].to_vec())
        .await
        .unwrap();
    let new = App::on_a_new_phone(&world, ALICE).await;
    let network = nearby(&world);
    let imported = everything_moves(&world, &network, &old, &new).await;
    let phone = new.close().await;
    let new = App::open(&world, phone).await;
    new.shows(Connection::Connected).await;
    assert!(!old.is_at_work().await);
    assert_eq!(everything_moves(&world, &network, &old, &new).await, imported);
    time_goes_by(&world, Duration::from_secs(30)).await;
    all_rest().await;
    assert!(!old.is_at_work().await);
}

/// The server knows who that is, whatever the code says.
#[tokio::test]
async fn only_the_phone_that_takes_the_account_over_gets_it() {
    let world = World::new();
    let network = nearby(&world);
    let old = App::set_up(&world, ALICE).await;
    let _bobs = App::set_up(&world, BOB).await;
    let bobs_new = App::on_a_new_phone(&world, BOB).await;
    let of_bob = bobs_new.receives(&network).await.unwrap().code().await.unwrap();
    let is_other = |error: UsirError| {
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Conflict, codes::OTHER_PHONE)
        );
    };
    is_other(old.sends_nothing(&network, &of_bob).await);

    let new = App::on_a_new_phone(&world, ALICE).await;
    let code = new.receives(&network).await.unwrap().code().await.unwrap();
    old.online.check_new_phone(&code).await.unwrap();
    is_other(old.sends_nothing(&network, &of_bob).await);
    for (user, device) in [
        (of_bob.user_id(), code.device_id()),
        (code.user_id(), of_bob.device_id()),
    ] {
        let address = "192.168.1.2:4000".parse().unwrap();
        let mixed = MigrationCode::new(user, device, &[1; 32], &[1; 32], vec![address]).unwrap();
        is_other(old.sends_nothing(&network, &mixed).await);
    }
    // The one that shows it is no old phone.
    is_other(new.sends_nothing(&network, &code).await);
    let nobody = App::open(&world, Phone::new(&world)).await;
    let refused = nobody.sends_nothing(&network, &code).await;
    assert_eq!(refused.code, client_codes::NO_SESSION);
    world.server.set_reachable(false);
    assert_eq!(old.sends_nothing(&network, &code).await.kind, ErrorKind::Network);
    world.server.set_reachable(true);

    // It does not want the account any more.
    new.account.log_out(false).await.unwrap();
    is_other(old.sends_nothing(&network, &code).await);
    assert!(old.is_at_work().await);

    // The server is the first to say that this login is over.
    old.host.set_network(NetworkState::Offline);
    old.shows(Connection::NoNetwork).await;
    let user = old.login().device.matrix.session().unwrap().user_id;
    world.server.matrix().expire_logins(&user);
    assert!(old.online.check_new_phone(&code).await.unwrap_err().is_login_over());
    assert_eq!(stands(&old.account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
}

#[tokio::test]
async fn only_a_phone_that_takes_the_account_over_receives_it() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    let new = App::open(&world, Phone::new(&world)).await;
    for app in [&old, &new] {
        assert_eq!(app.receives_nothing().await.kind, ErrorKind::InvalidInput);
    }

    // It waits until the server has heard of this phone.
    let rests = new.online.resting.rest().await.unwrap();
    world.log_in(&new.account, ALICE).await.unwrap();
    let mut waits = Box::pin(new.receives_nothing());
    all_rest().await;
    assert!(waits.as_mut().now_or_never().is_none());
    new.account.log_out(false).await.unwrap();
    assert_eq!(waits.await.code, client_codes::CLOSED);
    drop(rests);

    world.log_in(&new.account, ALICE).await.unwrap();
    world.server.set_reachable(false);
    takes(&world, SECOND, new.shows(Connection::ServerUnreachable)).await;
    assert_eq!(new.receives_nothing().await.kind, ErrorKind::Network);
}

/// What the migration was for is gone on that phone.
#[tokio::test]
async fn a_migration_ends_with_the_login_and_with_the_app() {
    let world = World::new();
    let [old, new] = with_many_messages(&world).await;
    let network = nearby(&world);
    let [mut sending, mut receiving] = begin(&network, &old, &new).await;
    takes(&world, TENTH, receiving.is_halfway()).await;
    new.account.log_out(false).await.unwrap();
    let ends = join(sending.is_interrupted(), receiving.ends());
    let (_, ended) = takes(&world, TENTH, ends).await.0;
    assert_eq!(ended.unwrap_err().code, client_codes::CLOSED);
    takes(&world, TENTH, old.shows(Connection::Connected)).await;

    // The old one closes.
    world.log_in(&new.account, ALICE).await.unwrap();
    new.shows(Connection::Connected).await;
    let [mut sending, mut receiving] = begin(&network, &old, &new).await;
    takes(&world, TENTH, receiving.is_halfway()).await;
    let closes = join(old.close(), join(sending.ends(), receiving.is_interrupted()));
    let (_, (ended, _)) = takes(&world, TENTH, closes).await.0;
    assert_eq!(ended.unwrap_err().code, client_codes::CLOSED);
    new.shows(Connection::Connected).await;
}

/// The system does not suspend an app in the middle of a write, and the
/// other phone does not wait for one that is suspended.
#[tokio::test]
async fn a_migration_ends_before_the_system_suspends_the_app() {
    let world = World::new();
    let [old, new] = with_many_messages(&world).await;
    let network = nearby(&world);
    for (at, app) in [&old, &new].into_iter().enumerate() {
        let [mut sending, mut receiving] = begin(&network, &old, &new).await;
        // It would be over before the time is: the new phone has everything
        // soon, and is not through before it has written it down.
        let archive = new.account.state().archive.unwrap();
        let paused = takes(&world, TENTH, archive.pause()).await.0.unwrap();
        takes(&world, TENTH, receiving.gets_to(Stage::Keys)).await;
        app.host.set_lifecycle(LifecycleState::Background);
        let mut lifecycle = app.host.lifecycle();
        let goes_on = async {
            let suspends = lifecycle.wait_for(|state| *state == LifecycleState::Suspending);
            drop(suspends.await.unwrap());
            drop(paused);
        };
        takes(&world, TENTH, join(app.online.rest_in_background(), goes_on)).await;
        let at_rest = *app.online.resting.at_rest.borrow();
        assert_eq!(at_rest, Some(signals::Stand::Suspended));
        let both = join(sending.is_interrupted(), receiving.is_interrupted());
        let (on_old, on_new) = takes(&world, SECOND, both).await.0;
        let own = if at == 0 { on_old } else { on_new };
        assert_eq!(own, "the system suspends the app");
        app.host.set_lifecycle(LifecycleState::Foreground);
        for app in [&old, &new] {
            app.shows(Connection::Connected).await;
        }
    }
}

/// What comes over is written down until the new phone lets everything else go
/// on, and the system waits for that. The old one writes nothing, and may rest
/// for a long time.
#[tokio::test]
async fn the_system_waits_for_the_phone_that_takes_things_in() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let session = signals::Session::of(&app.account.state()).unwrap();
    let at_rest = || *app.online.resting.at_rest.borrow();
    for takes_in in [true, false] {
        let others = app.online.others(&session, takes_in);
        others.stop().await.unwrap();
        app.host.set_lifecycle(LifecycleState::Background);
        let goes_on = async {
            world.clock.sleep(Duration::from_secs(60)).await;
            assert_eq!(at_rest() != Some(signals::Stand::Suspended), takes_in);
            others.go_on().await;
        };
        takes(&world, SECOND, join(app.online.rest_in_background(), goes_on)).await;
        assert_eq!(at_rest(), Some(signals::Stand::Suspended));
        app.host.set_lifecycle(LifecycleState::Foreground);
        app.shows(Connection::Connected).await;
    }
}
