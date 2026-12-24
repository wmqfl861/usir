// SPDX-License-Identifier: AGPL-3.0-only

//! The name of the account.

use serde_json::Value;
use usir_types::{Archive, ErrorKind, error};

use super::settings::Shown;
use super::*;
use crate::SystemClock;

impl App {
    pub(super) fn user_id(&self) -> UserId {
        self.account.state().account.unwrap().user_id
    }

    /// Follows the name of the account; `None` without an account.
    pub(super) fn name(&self) -> Shown<Option<Option<String>>> {
        let own = self.online.own_profile();
        Shown::of(own.map(|own| own.map(|own| own.name)))
    }

    /// Until others get to see `name`.
    #[track_caller]
    fn others_see(&self, name: Option<&str>) -> impl Future<Output = ()> + use<> {
        let (matrix, user) = (self.login().device.matrix, self.user_id());
        let name = name.map(Value::from);
        eventually(move || {
            let seen = matrix.profile_field(&user, "displayname").now_or_never();
            seen.unwrap().unwrap() == name
        })
    }

    /// Until this phone knows that the server has the name.
    pub(super) async fn has_settled(&self) {
        let archive = self.account.state().archive.unwrap();
        for _ in 0..2000 {
            let kept = archive.record("profile", "own").await.unwrap().unwrap_or_default();
            if !String::from_utf8(kept).unwrap().contains("named_by") {
                return;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the server has not got the name");
    }
}

fn is(name: &str) -> Option<Option<String>> {
    Some(Some(name.to_owned()))
}

#[tokio::test]
async fn the_name_of_the_account_is_what_its_server_shows() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let name = app.name();
    name.is(None).await;
    let nobody = app.online.set_name(Some("爱丽丝")).await.unwrap_err();
    assert_eq!(nobody.code, error::codes::NO_SESSION);

    world.log_in(&app.account, ALICE).await.unwrap();
    name.is(Some(None)).await;
    let own = app.online.own_profile().next().await.unwrap().unwrap();
    assert_eq!((own.user_id, own.avatar), (app.user_id(), None));
    app.online.set_name(Some(" 爱丽丝\n")).await.unwrap();
    name.is(is("爱丽丝")).await;
    app.others_see(Some("爱丽丝")).await;
    app.online.set_name(None).await.unwrap();
    name.is(Some(None)).await;
    app.others_see(None).await;
    app.online.set_name(Some("爱丽丝")).await.unwrap();
    app.has_settled().await;

    // While the app is closed it changes on the server. The phone knows the
    // last one until it hears of that.
    let user = app.user_id();
    let phone = app.close().await;
    let server = world.server.matrix();
    server.set_global_name(&user, Some("爱丽丝二")).unwrap();
    world.server.set_reachable(false);
    let app = App::open(&world, phone).await;
    let name = app.name();
    name.is(is("爱丽丝")).await;
    app.shows(Connection::ServerUnreachable).await;
    world.server.set_reachable(true);
    app.host.set_network(NetworkState::Cellular);
    name.is(is("爱丽丝二")).await;

    // It stays when nobody is logged in, and nothing can change it.
    app.account.log_out(true).await.unwrap();
    let over = app.online.set_name(Some("书虫")).await.unwrap_err();
    assert_eq!(over.code, error::codes::NO_SESSION);
    all_rest().await;
    name.is(is("爱丽丝二")).await;
    app.account.log_out(false).await.unwrap();
    name.is(None).await;
}

#[tokio::test]
async fn a_name_is_not_empty_and_not_too_long() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let longest = "字".repeat(64);
    app.online.set_name(Some(&format!("  {longest}  "))).await.unwrap();
    for name in ["", " \n ", &format!("{longest}字")] {
        let refused = app.online.set_name(Some(name)).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput, "{name:?}");
    }
    app.others_see(Some(&longest)).await;
}

#[tokio::test]
async fn a_new_name_shows_at_once_and_goes_out_when_the_server_is_there() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    app.online.set_name(Some("爱丽丝")).await.unwrap();
    app.has_settled().await;

    world.server.set_reachable(false);
    app.online.set_name(Some("小爱")).await.unwrap();
    app.online.set_name(Some("书虫")).await.unwrap();
    app.name().is(is("书虫")).await;
    // Also when the app is closed before that.
    let phone = app.close().await;
    let app = App::open(&world, phone).await;
    app.name().is(is("书虫")).await;
    app.shows(Connection::ServerUnreachable).await;
    let others_see = world.server.matrix().global_name(&app.user_id());
    assert_eq!(others_see.as_deref(), Some("爱丽丝"));
    world.server.set_reachable(true);
    app.host.set_network(NetworkState::Cellular);
    app.others_see(Some("书虫")).await;
    app.has_settled().await;
    app.name().is(is("书虫")).await;

    // The server has got it and could not say so. It gets it once more, with
    // the end of the next sync. First the direct chats try again what they
    // could not do without the server.
    world.clock.advance(Duration::from_secs(5));
    eventually(|| world.clock.pending_sleeps() == 1).await;
    world.server.lose_next_answer();
    app.online.set_name(None).await.unwrap();
    app.others_see(None).await;
    all_rest().await;
    world.clock.advance(Duration::from_secs(30));
    app.has_settled().await;
    app.name().is(Some(None)).await;
}

#[tokio::test]
async fn a_new_name_does_not_stay_when_the_server_refuses_it() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let name = app.name();
    app.online.set_name(Some("爱丽丝")).await.unwrap();
    app.has_settled().await;
    world.server.set_reachable(false);
    app.online.set_name(Some("书虫")).await.unwrap();
    name.is(is("书虫")).await;
    world.server.matrix().fix_names();
    world.server.set_reachable(true);
    app.host.set_network(NetworkState::Cellular);
    name.is(is("爱丽丝")).await;
    app.has_settled().await;
}

#[tokio::test]
async fn a_name_from_before_the_login_does_not_go_out() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (name, user) = (app.name(), app.user_id());
    world.server.set_reachable(false);
    app.online.set_name(Some("爱丽丝")).await.unwrap();
    app.account.log_out(true).await.unwrap();
    name.is(is("爱丽丝")).await;

    // The account goes on on another phone and gets another name there.
    world.server.set_reachable(true);
    world.server.matrix().set_global_name(&user, Some("书虫")).unwrap();
    world.log_in(&app.account, ALICE).await.unwrap();
    name.is(is("书虫")).await;
    app.others_see(Some("书虫")).await;
}
