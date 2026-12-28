// SPDX-License-Identifier: AGPL-3.0-only

//! The operator of the server suspends the account.

use usir_dm::engine::Progress;
use usir_types::error::codes::M_USER_DEACTIVATED;
use usir_types::server_api::{CodeAddress, Suspension};
use usir_types::{ReportReason, UsirError};

use super::modules::{SECOND, in_time, start_chat, takes, waiting};
use super::*;
use crate::test_phone::{BOB, NAME};

const MINUTE: Duration = Duration::from_secs(60);

/// What the operator says about an account that they suspend now.
pub(super) fn suspended(world: &World) -> Suspension {
    let now = world.clock.now();
    Suspension {
        since: now,
        appeal_until: now.saturating_add(Duration::from_secs(30 * 24 * 60 * 60)),
        reason: Some(ReportReason::Harassment),
        message: Some("三次了。\n再有就删掉。".to_owned()),
    }
}

impl App {
    /// Until this phone knows that about its account.
    #[track_caller]
    pub(super) fn knows(&self, suspension: &Option<Suspension>) -> impl Future<Output = ()> + use<> {
        let (account, suspension) = (self.account.clone(), suspension.clone());
        eventually(move || account.state().suspension == suspension)
    }

    /// The operator suspends the account, or lets it go on, and what works for
    /// it on this phone goes by that.
    pub(super) async fn is_told(&self, world: &World, suspension: Option<Suspension>) {
        world.server.set_suspension(&self.user_id(), suspension.clone());
        takes(world, SECOND, self.knows(&suspension)).await;
        in_time(world, || async {
            self.modules().await.suspended == suspension.is_some()
        })
        .await;
    }
}

#[tokio::test]
async fn a_suspension_makes_the_modules_anew_and_so_does_its_end() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let mut begun = app.next_modules();
    begun.next().await.unwrap();
    assert!(!app.modules().await.suspended);
    for suspension in [Some(suspended(&world)), None] {
        // The server has said how it is before that.
        takes(&world, SECOND, world.clock.sleep(MINUTE)).await;
        world.server.set_suspension(&app.user_id(), suspension.clone());
        let ((), wait) = takes(&world, SECOND, app.knows(&suspension)).await;
        assert!(wait > 3 * MINUTE && wait < 10 * MINUTE, "{wait:?}");
        // At once: the clock stands still, and the server has no news for the
        // sync.
        begun.next().await.unwrap();
        assert_eq!(app.modules().await.suspended, suspension.is_some());
        assert_eq!(stands(&app.account), (Phase::SignedIn, None), "the login goes on");
    }
}

#[tokio::test]
async fn the_phone_remembers_a_suspension() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (user, suspension) = (app.user_id(), Some(suspended(&world)));
    world.server.set_suspension(&user, suspension.clone());
    takes(&world, SECOND, app.knows(&suspension)).await;
    let phone = app.close().await;

    // The app opens without the server, which may have lifted it meanwhile.
    world.server.set_suspension(&user, None);
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    assert_eq!(app.account.state().suspension, suspension);
    assert!(app.modules().await.suspended);
    app.shows(Connection::ServerUnreachable).await;
    for _ in 0..20 {
        world.clock.advance(MINUTE);
        all_rest().await;
    }
    assert_eq!(app.account.state().suspension, suspension);
    world.server.set_reachable(true);
    app.host.set_network(NetworkState::Cellular);
    app.knows(&None).await;
    eventually(|| world.clock.pending_sleeps() == 1).await;
    assert!(!app.modules().await.suspended);
}

/// Without a login nobody knows what the operator says now.
#[tokio::test]
async fn a_suspension_does_not_show_after_the_login() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (user, suspension) = (app.user_id(), Some(suspended(&world)));
    world.server.set_suspension(&user, suspension.clone());
    takes(&world, SECOND, app.knows(&suspension)).await;
    app.account.log_out(true).await.unwrap();
    assert_eq!(app.account.state().suspension, None);
    assert_eq!(stands(&app.account), (Phase::ReadOnly, Some(Reason::LoggedOut)));

    // Whoever is suspended can still log in, and is at once told so again.
    world.log_in(&app.account, ALICE).await.unwrap();
    assert_eq!(app.account.state().suspension, suspension);
    world.server.set_suspension(&user, None);
    // It may have asked once more before that, and then waits for a while.
    takes(&world, SECOND, app.knows(&None)).await;

    // It is not said of the next account on this phone.
    world.server.set_suspension(&user, suspension.clone());
    takes(&world, SECOND, app.knows(&suspension)).await;
    app.account.log_out(false).await.unwrap();
    world.log_in(&app.account, BOB).await.unwrap();
    assert_eq!(app.account.state().suspension, None);
}

/// Once the time to appeal is over, the operator stops the account. The phone
/// finds out by itself what must have happened, and for certain when the user
/// logs in again.
#[tokio::test]
async fn the_operator_stops_an_account() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (user, suspension) = (app.user_id(), Some(suspended(&world)));
    world.server.set_suspension(&user, suspension.clone());
    takes(&world, SECOND, app.knows(&suspension)).await;
    let phone = app.close().await;
    world.clock.advance(Duration::from_secs(30 * 24 * 60 * 60));
    world.server.stop_account(&user);
    let app = App::open(&world, phone).await;
    let stopped = (Phase::ReadOnly, Some(Reason::AccountStopped));
    eventually(|| stands(&app.account) == stopped).await;
    assert_eq!(app.account.state().suspension, suspension);

    let (logins, address) = (app.phone.logins(&app.account), CodeAddress::Email(ALICE.to_owned()));
    logins.send_code(NAME, &address, None).await.unwrap();
    let code = world.server.last_code(&address).unwrap();
    let refused = logins.log_in_with_code(&code, None).await.unwrap_err();
    assert_eq!(refused.code, M_USER_DEACTIVATED);
    assert_eq!(stands(&app.account), (Phase::ReadOnly, Some(Reason::AccountGone)));
    assert_eq!(app.account.state().suspension, suspension);
}

#[tokio::test]
async fn a_refusal_makes_the_phone_ask_at_once() {
    for is_picture in [false, true] {
        let world = World::new();
        let app = App::of_alice(&world).await;
        let before = "mxc://fake.usir.test/before";
        world
            .server
            .matrix()
            .set_global_avatar(&app.user_id(), Some(before))
            .unwrap();
        // The server has just said that there is none.
        takes(&world, SECOND, world.clock.sleep(10 * SECOND)).await;
        let suspension = Some(suspended(&world));
        world.server.set_suspension(&app.user_id(), suspension.clone());
        let mut begun = app.next_modules();
        begun.next().await.unwrap();
        // The clock stands still for all of this.
        let change = async || match is_picture {
            false => app.online.set_name(Some("爱丽丝")).await,
            true => app.online.set_avatar(None).await,
        };
        change().await.unwrap();
        app.knows(&suspension).await;
        // What others see is back before everything begins anew. Whoever keeps
        // what worked until now without reading on holds that up.
        let own = async { app.online.own_profile().next().await };
        let (own, again) = tokio::join!(own, begun.next());
        let own = own.unwrap().unwrap();
        assert_eq!((own.name, own.avatar.as_deref()), (None, Some(before)));

        // From then on it does not ask the server.
        again.unwrap();
        assert_eq!(change().await.unwrap_err(), UsirError::suspended());
        app.name().is(Some(None)).await;
    }
}

/// A server that refuses something for a suspension and does not know of any
/// is not asked each time.
#[tokio::test]
async fn refusals_make_the_phone_ask_once_a_minute() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    takes(&world, SECOND, world.clock.sleep(10 * SECOND)).await;
    let user = app.user_id();
    world.server.matrix().set_suspended(&user, true);
    let refuse = async || {
        app.online.set_name(Some("爱丽丝")).await.unwrap();
        // Right after the name that others see is back, the phone asks.
        app.name().is(Some(None)).await;
        all_rest().await;
    };
    refuse().await;
    assert_eq!(app.account.state().suspension, None);

    let suspension = Some(suspended(&world));
    world.server.set_suspension(&user, suspension.clone());
    refuse().await;
    assert_eq!(app.account.state().suspension, None, "it has just asked");
    let ((), wait) = takes(&world, SECOND, app.knows(&suspension)).await;
    assert!(wait > MINUTE / 2 && wait < 3 * MINUTE, "{wait:?}");
}

/// Also when the direct chats send by themselves. What they could not send
/// goes once the suspension is over.
#[tokio::test]
async fn a_message_waits_until_a_suspension_is_over() {
    let world = World::new();
    let (alice, bob) = (App::set_up(&world, ALICE).await, App::set_up(&world, BOB).await);
    let chat = start_chat(&alice, &bob).await;
    // The phones reach each other only through the server.
    bob.host.set_lifecycle(LifecycleState::Background);
    let suspension = Some(suspended(&world));
    world.server.set_suspension(&alice.user_id(), suspension.clone());
    let mut begun = alice.next_modules();
    begun.next().await.unwrap();
    alice.send(&chat, "你好").await;
    let ((), wait) = takes(&world, SECOND, alice.knows(&suspension)).await;
    assert!(wait < 3 * MINUTE, "{wait:?}");
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    let progress = async || waiting(&alice, &chat).await.pop().unwrap().progress;
    assert_eq!(progress().await, Progress::Failed(UsirError::suspended()));

    world.server.set_suspension(&alice.user_id(), None);
    takes(&world, SECOND, begun.next()).await.0.unwrap();
    in_time(&world, async || progress().await == Progress::Sent).await;
    assert_eq!(bob.says(&chat).await, [""; 0]);
    bob.host.set_lifecycle(LifecycleState::Foreground);
    in_time(&world, async || bob.says(&chat).await == ["你好"]).await;
}
