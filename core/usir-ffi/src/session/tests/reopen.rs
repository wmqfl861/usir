// SPDX-License-Identifier: AGPL-3.0-only

//! The system has taken the pages of the app and left its process, and the user
//! opens the app again.

use tokio::task::JoinHandle;
use usir_core::online::Connection;
use usir_types::Clock;
use usir_types::error::codes;

use super::*;
use crate::api::app::UsirApp;

const STEP: Duration = Duration::from_millis(50);

impl Phone {
    /// Asks for a picture, which waits for as long as there is no network. The
    /// page that wants it does not hear the answer any more.
    async fn waits_for_a_picture(&self) -> JoinHandle<Result<Vec<u8>, UsirError>> {
        self.core.set_network(NetworkKind::None);
        let mut connection = self.core.online.connection();
        let offline = connection.wait_for(|now| *now == Connection::NoNetwork);
        offline.await.unwrap();
        let app = UsirApp {
            core: self.core.clone(),
        };
        let asks = async move { app.picture("mxc://fake.usir.test/none".to_owned(), 96).await };
        let waits = tokio::spawn(asks);
        for _ in 0..20 {
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        assert!(!waits.is_finished());
        waits
    }
}

/// How long `phone` takes to open its app again, and that app.
async fn opened_again(world: &World, phone: Phone) -> (Phone, Duration) {
    let began = world.clock.now();
    let phone = world.open_again(phone).await;
    (phone, world.clock.now().saturating_duration_since(began))
}

#[tokio::test]
async fn it_opens_while_something_waits_for_a_network() {
    let world = World::new();
    let phone = world.phone().await;
    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    let waits = phone.waits_for_a_picture().await;
    let (phone, took) = opened_again(&world, phone).await;
    assert!(took < Duration::from_secs(3), "{took:?}");
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
    assert_eq!(waits.await.unwrap().unwrap_err().code, codes::CLOSED);
    // And the next time as well.
    let (phone, _) = opened_again(&world, phone).await;
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
}

/// An answer that comes to no page any more is never dropped.
#[tokio::test]
async fn it_opens_although_somebody_keeps_the_one_before() {
    let world = World::new();
    let phone = world.phone().await;
    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    let before = phone.core.clone();
    let (phone, took) = opened_again(&world, phone).await;
    assert!(took < Duration::from_secs(3), "{took:?}");
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;

    let old = AuthApi::new(before);
    assert_eq!(old.log_out(false).await.unwrap_err().code, codes::CLOSED);
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
    let mut connection = phone.core.online.connection();
    let connected = connection.wait_for(|now| *now == Connection::Connected);
    world.meanwhile(STEP, connected).await.unwrap();
}

/// The phone is in a tunnel in the middle of the login.
#[tokio::test]
async fn it_opens_in_the_middle_of_a_login() {
    let world = World::new();
    let phone = world.phone().await;
    world.server.set_slow_to_log_in(true);
    let (auth, code) = (
        AuthApi::new(phone.core.clone()),
        phone.gets_a_code(&world, "alice@mail.test").await,
    );
    let logs_in = tokio::spawn(async move { auth.log_in_with_code(code, None).await });
    let archive = phone.dir.path().join("archive");
    while fs::read_dir(&archive).map_or(0, Iterator::count) == 0 {
        SystemClock.sleep(Duration::from_millis(5)).await;
    }
    let (phone, took) = opened_again(&world, phone).await;
    assert!(took < Duration::from_secs(8), "{took:?}");
    phone.hears(state(SessionPhase::SignedOut, None, None)).await;
    logs_in.await.unwrap().unwrap_err();

    world.server.set_slow_to_log_in(false);
    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    phone.hears(state(SessionPhase::SignedIn, user.as_deref(), None)).await;
}
