// SPDX-License-Identifier: AGPL-3.0-only

//! The user has to log in again on their phone, perhaps because the operator of
//! the server had everybody do that. The phone goes on with the encryption that
//! it had.

use std::collections::BTreeSet;

use usir_dm::view;
use usir_security::provider::SetUp;
use usir_types::MasterKey;

use super::backups::with_a_key;
use super::modules::{TENTH, takes};
use super::repairing::Talk;
use super::security::Heard;
use super::*;
use crate::test_phone::BOB;

/// The kinds of accounts.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// Nothing but the phone has its keys.
    Regular,
    WithPassword,
    Key,
}

impl Kind {
    async fn on_a_phone(self, world: &World) -> App {
        match self {
            Self::Regular => App::set_up(world, ALICE).await,
            Self::WithPassword => App::set_up_with_password(world, ALICE).await,
            Self::Key => with_a_key(world).await,
        }
    }

    async fn logs_in_on(self, world: &World, app: &App) {
        match self {
            Self::Key => app.logs_in_with_the_key(world).await,
            _ => world.log_in(&app.account, ALICE).await.unwrap(),
        }
    }
}

impl App {
    /// The sessions whose messages this phone can decrypt.
    async fn sessions(&self) -> BTreeSet<String> {
        let room_keys = self.login().device.crypto.export_room_keys().await.unwrap();
        let sessions = room_keys.map(|room_key| room_key.unwrap()["session_id"].as_str().unwrap().to_owned());
        sessions.collect().await
    }

    /// How many devices this phone has the stores of.
    fn stores(&self) -> usize {
        self.phone.places().1
    }

    /// Waits until the phone has set itself up as far as that, and has nothing
    /// of an earlier login any more.
    async fn has_moved_on(&self, world: &World, how_far: SetUp) {
        takes(world, TENTH, async {
            self.has_set_up(how_far).await;
            eventually(|| self.stores() == 1).await;
        })
        .await;
    }
}

/// Everybody who was logged in goes on where they were, and hears of nobody
/// else that they have another identity now.
#[tokio::test]
async fn a_talk_goes_on_after_everybody_had_to_log_in_again() {
    for kind in [Kind::Regular, Kind::WithPassword, Kind::Key] {
        let world = World::new();
        let alice = kind.on_a_phone(&world).await;
        let (talk, alice) = Talk::begins_with(world, alice).await;
        let (world, both) = (&talk.world, [&alice, &talk.bob]);
        let shown = || both.map(|app| world.server.matrix().shown_identity(&app.user_id()));
        let (before, heard) = (shown(), both.map(Heard::by));
        for what in ["three", "four"] {
            let mut had = Vec::new();
            for app in both {
                had.push((app.login().device_id, app.sessions().await, talk.said(app).await));
                app.login_ends(world, Reason::LogInAgain).await;
            }
            kind.logs_in_on(world, &alice).await;
            world.log_in(&talk.bob.account, BOB).await.unwrap();
            for (app, (device, sessions, said)) in both.iter().zip(had) {
                app.has_moved_on(world, SetUp::Ready).await;
                assert_ne!(app.login().device_id, device);
                assert!(app.sessions().await.is_superset(&sessions), "{kind:?}");
                assert_eq!(talk.said(app).await, said, "{kind:?}");
            }
            assert_eq!(shown(), before, "{kind:?}");
            talk.goes_on(&alice, what).await;
            for app in both {
                let archive = app.account.state().archive.unwrap();
                let chat = view::chat(archive, Arc::new(world.clock.clone()), talk.chat.clone());
                assert_eq!(chat.boxed().next().await.unwrap().alerts, [], "{kind:?}");
            }
        }
        for heard in heard {
            assert_eq!(heard.concerns(), [], "{kind:?}");
            assert!(!heard.stages().contains(&Encryption::NotHeld), "{:?}", heard.stages());
        }
    }
}

/// The app is closed, or the phone has no network, before it has got to it.
#[tokio::test]
async fn an_app_that_was_closed_goes_on_with_it() {
    for kind in [Kind::Regular, Kind::WithPassword, Kind::Key] {
        let world = World::new();
        let app = kind.on_a_phone(&world).await;
        let held = app.holds().await;
        app.login_ends(&world, Reason::LogInAgain).await;
        app.host.set_network(NetworkState::Offline);
        kind.logs_in_on(&world, &app).await;
        app.shows(Connection::NoNetwork).await;
        let app = App::open(&world, app.close().await).await;
        app.has_moved_on(&world, SetUp::Ready).await;
        assert_eq!(app.holds().await, held, "{kind:?}");
    }
}

/// The server shows another identity of the account for now. The phone keeps
/// the keys until they are good for something again.
#[tokio::test]
async fn the_keys_wait_until_the_server_shows_their_identity() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let (server, user, held) = (world.server.matrix(), app.user_id(), app.holds().await);
    let own = server.shown_identity(&user).unwrap();
    app.login_ends(&world, Reason::LogInAgain).await;
    server.show_identity(&user, &MasterKey::new("another")).unwrap();
    world.log_in(&app.account, ALICE).await.unwrap();
    takes(&world, TENTH, app.has_set_up(SetUp::NotHeld)).await;

    let app = App::open(&world, app.close().await).await;
    takes(&world, TENTH, app.has_set_up(SetUp::NotHeld)).await;
    assert_eq!(app.stores(), 2);

    server.show_identity(&user, &own).unwrap();
    drop(app.modules().await.keys_may_change());
    app.has_moved_on(&world, SetUp::Ready).await;
    assert_eq!(app.holds().await, held);
}

/// Somebody has ended the login, or has had the account on another phone since.
/// Whoever then logs in here has to bring the keys, as on any other phone.
#[tokio::test]
async fn nothing_comes_from_a_login_that_somebody_has_ended() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    app.login_ends(&world, Reason::DeviceGone).await;
    world.log_in(&app.account, ALICE).await.unwrap();
    app.has_moved_on(&world, SetUp::NotHeld).await;

    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    app.login_ends(&world, Reason::LogInAgain).await;
    let other = App::on_a_new_phone(&world, ALICE).await;
    other.account.complete_takeover().await.unwrap();
    other.has_moved_on(&world, SetUp::NotHeld).await;
    world.log_in(&app.account, ALICE).await.unwrap();
    assert_eq!(stands(&app.account).0, Phase::TakeoverPending);
    app.account.complete_takeover().await.unwrap();
    app.has_moved_on(&world, SetUp::NotHeld).await;
}
