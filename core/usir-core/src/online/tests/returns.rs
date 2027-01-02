// SPDX-License-Identifier: AGPL-3.0-only

//! The user puts the phone away and comes back, which they do fifty times a
//! day. iOS suspends the app in between, and everything that works for the
//! account is made anew.

use std::future::poll_fn;
use std::pin::pin;
use std::task::Poll;

use usir_security::provider::Recovery;
use usir_testkit::clock::PhoneClock;
use usir_types::ConversationId;
use usir_types::crypto::RECOVERY_NOTE_EVENT_TYPE;
use usir_types::error::codes;

use super::modules::{PASSWORD, SECOND, TENTH, in_time, time_goes_by};
use super::security::Heard;
use super::standing::suspended;
use super::*;

const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl App {
    /// How many requests the server gets when the user puts the phone away for
    /// so long that the system suspends the app, and comes back after
    /// `meanwhile`.
    async fn asks_after(&self, world: &World, meanwhile: impl FnOnce()) -> u64 {
        self.settles(world).await;
        let before = world.server.requests();
        self.is_suspended_for_a_while(world, meanwhile).await;
        self.settles(world).await;
        world.server.requests() - before
    }

    /// The user leaves it, and nothing of it goes on.
    async fn stops(&self, world: &World) {
        self.host.set_lifecycle(LifecycleState::Background);
        takes(world, SECOND, self.online.rest_in_background()).await;
    }

    /// The system suspends the app in the middle of `call`, as soon as that has
    /// changed what there is to `see`. Then the user is back.
    async fn is_cut_off<S: PartialEq, T>(
        &self,
        world: &World,
        see: impl Fn() -> S,
        call: impl Future<Output = usir_types::Result<T>>,
    ) {
        let matrix = world.server.matrix();
        // So it comes back to here before each thing that it does.
        matrix.have_stores_take_turns();
        let (before, mut call) = (see(), pin!(call));
        poll_fn(|cx| {
            assert!(call.as_mut().poll(cx).is_pending(), "it is done already");
            match see() == before {
                true => Poll::Pending,
                false => Poll::Ready(()),
            }
        })
        .await;
        // It gets no further, however long the app takes to stop.
        matrix.stand_still(true);
        self.host.set_lifecycle(LifecycleState::Background);
        let ends = async {
            let cut = call.await;
            matrix.stand_still(false);
            cut
        };
        let (cut, _) = futures::join!(ends, takes(world, TENTH, self.online.rest_at_once()));
        assert_eq!(cut.err().map(|error| error.code), Some(codes::TIMEOUT.to_owned()));
        self.host.set_lifecycle(LifecycleState::Foreground);
        self.shows(Connection::Connected).await;
    }

    /// Whether it has done everything for the identity of the account, if that
    /// is a new one.
    async fn is_done_with_it(&self) -> bool {
        !self.modules().await.identity.is_half_reset().await.unwrap()
    }

    /// Until it only waits for news.
    pub(super) async fn settles(&self, world: &World) {
        self.shows(Connection::Connected).await;
        self.has_begun_to_chat().await;
        for _ in 0..5 {
            time_goes_by(world, SECOND).await;
        }
    }

    /// Until the direct chats have read the archive, before which they answer
    /// nobody, and have looked after their push rule.
    async fn has_begun_to_chat(&self) {
        let nowhere = ConversationId::new("nowhere");
        assert!(self.modules().await.chats.open(&nowhere).await.is_err());
        all_rest().await;
    }
}

#[tokio::test]
async fn whoever_comes_back_asks_for_nothing_that_is_not_due() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    app.settles(&world).await;
    let before = world.server.requests();
    app.host.set_lifecycle(LifecycleState::Background);
    app.shows(Connection::Connecting).await;
    app.host.set_lifecycle(LifecycleState::Foreground);
    app.settles(&world).await;
    let usual = world.server.requests() - before;
    for _ in 0..3 {
        let identity = app.modules().await.identity;
        let asked = app.asks_after(&world, || ()).await;
        assert!(!Arc::ptr_eq(&identity, &app.modules().await.identity));
        // The direct chats look after their push rule whenever they begin.
        assert!(asked <= usual + 1, "{asked} and not {usual}");
    }
}

/// Also when the user sets the clock of the phone meanwhile.
#[tokio::test]
async fn what_has_become_due_is_asked_for() {
    for minutes_ahead in [0, 24 * 60, -365 * 24 * 60] {
        let world = World::new();
        let clock = PhoneClock::new(Arc::new(world.clock.clone()));
        let app = App::set_up_with(Arc::new(clock.clone()), &world, ALICE).await;
        app.online.set_recovery(PASSWORD).await.unwrap();
        let usual = app.asks_after(&world, || ()).await;
        clock.set_ahead(minutes_ahead);
        let mut asked = Vec::new();
        for time in [MINUTE, 10 * MINUTE, DAY, MINUTE] {
            asked.push(app.asks_after(&world, || world.clock.advance(time)).await - usual);
        }
        // What the server says about itself and about the account, and once a
        // day also the keys.
        assert_eq!(asked, [0, 2, 4, 0], "{minutes_ahead}");
    }
}

/// What an import brings, for one, can have to do with any of it.
#[tokio::test]
async fn after_anything_else_everything_is_asked_for() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let (name, user) = (app.name(), app.user_id());
    let (server, before) = (world.server.matrix(), world.server.matrix().global_name(&user));
    let renamed = |name| server.set_global_name(&user, Some(name)).unwrap();
    app.settles(&world).await;

    // As a rule nobody but this phone does that, so it asks once.
    renamed("爱丽丝");
    app.asks_after(&world, || ()).await;
    name.is(Some(before)).await;

    let (rests, _) = takes(&world, TENTH, app.online.resting.rest()).await;
    drop(rests.unwrap());
    name.is(Some(Some("爱丽丝".into()))).await;

    renamed("爱丽丝二");
    app.is_told(&world, Some(suspended(&world))).await;
    takes(&world, SECOND, name.is(Some(Some("爱丽丝二".into())))).await;
}

/// What they do with the keys goes by what has happened meanwhile.
#[tokio::test]
async fn nobody_asks_before_the_server_is_there_again() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    app.settles(&world).await;
    app.stops(&world).await;
    world.server.set_reachable(false);
    // Nobody counts a sync that fails like this, and another one may be due.
    let silence = UsirError::network("nobody answers");
    let matrix = world.server.matrix();
    matrix.fail_syncs(&app.login().device_id, Some(silence));
    app.host.set_lifecycle(LifecycleState::Foreground);
    takes(&world, SECOND, app.shows(Connection::ServerUnreachable)).await;
    app.has_begun_to_chat().await;
    let before = world.server.requests();
    drop(app.modules().await.user_is_at_keys());
    all_rest().await;
    assert_eq!(world.server.requests(), before);
}

/// Nobody sees any more to what the user has done last when they go.
#[tokio::test]
async fn what_happened_just_before_or_meanwhile_counts() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let usual = app.asks_after(&world, || ()).await;

    // Everything stops as soon as the new name is written down. The app is told
    // of that only when the archive is faster than this looks.
    let matrix = world.server.matrix();
    matrix.stand_still(true);
    let mut naming = Box::pin(app.online.set_name(Some("爱丽丝")));
    let _ = (&mut naming).now_or_never();
    app.has_written("爱丽丝").await;
    app.is_suspended_for_a_while(&world, || matrix.stand_still(false)).await;
    app.has_settled().await;
    drop(naming);

    // The user was at the keys of the account, which may be others now.
    let at_keys = app.online.with(|modules| async move {
        let _at_keys = modules.user_is_at_keys();
        std::future::pending::<usir_types::Result<()>>().await
    });
    let at_keys = tokio::spawn(at_keys);
    all_rest().await;
    assert!(app.asks_after(&world, || ()).await > usual);
    at_keys.await.unwrap().unwrap_err();
    assert_eq!(app.asks_after(&world, || ()).await, usual);

    let user = app.user_id();
    let another_logs_in = || {
        let device = world.server.matrix().logged_in_client(user.localpart().unwrap());
        drop(device.now_or_never().unwrap());
    };
    assert!(app.asks_after(&world, another_logs_in).await > usual);
    assert_eq!(app.asks_after(&world, || ()).await, usual);
}

/// The system suspends the app in the middle of something that the user does
/// with the keys of the account, and nobody knows how far that had come. So
/// this phone looks as soon as they are back, and does the rest: until then
/// nobody may be able to write to the account.
#[tokio::test]
async fn what_was_cut_off_goes_on() {
    let world = World::new();
    let matrix = world.server.matrix();
    let app = App::of_careful_alice(&world).await;
    let (heard, user) = (Heard::by(&app), app.user_id());
    app.settles(&world).await;

    let noted = || matrix.account_data(&user, RECOVERY_NOTE_EVENT_TYPE);
    app.is_cut_off(&world, noted, app.online.set_recovery(PASSWORD)).await;
    heard.is(|now| now.recovery == Some(Recovery::Missing)).await;

    let shown = || matrix.shown_identity(&user);
    let starts_over = async {
        let key = app.login().device.crypto.generate_recovery_key().unwrap();
        let reauth = app.starts_over(key.expose()).await;
        let code = code_for(&world, &reauth).await;
        reauth.verify_code(&code, None).await
    };
    app.is_cut_off(&world, shown, starts_over).await;
    in_time(&world, async || app.is_done_with_it().await).await;
}
