// SPDX-License-Identifier: AGPL-3.0-only

//! The name and the picture of the account.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::TempDir;
use usir_media::Avatar;
use usir_testkit::matrix::FileRequest;
use usir_types::error_codes::USIR_MEDIA_QUOTA_EXCEEDED;
use usir_types::media::MediaUse;
use usir_types::{Archive, ErrorKind, MediaUri, error};

use super::modules::time_goes_by;
use super::settings::Shown;
use super::*;
use crate::SystemClock;

/// For so long the server keeps a file that nobody shows.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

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

    /// Until this phone knows that the server has the name and the picture.
    pub(super) async fn has_settled(&self) {
        let is_told = |kept: &str| !kept.contains("named_by") && !kept.contains("pictured_by");
        self.keeps(is_told).await;
    }

    /// Until this phone has written down `name`.
    pub(super) async fn has_written(&self, name: &str) {
        self.keeps(|kept| kept.contains(name)).await;
    }

    /// Until what it keeps of the profile is `so`.
    async fn keeps(&self, so: impl Fn(&str) -> bool) {
        let archive = self.its_archive();
        until(async || {
            let kept = archive.record("profile", "own").await.unwrap().unwrap_or_default();
            so(&String::from_utf8(kept).unwrap())
        })
        .await;
    }

    /// Follows the picture of the account.
    fn picture(&self) -> Shown<Option<String>> {
        let own = self.online.own_profile();
        Shown::of(own.map(|own| own?.avatar))
    }

    /// Gives the account the picture in the file at `path`, which it shows at
    /// once.
    pub(super) async fn takes_picture(&self, path: &Path) -> MediaUri {
        self.online.set_avatar(Some(path)).await.unwrap();
        let own = self.online.own_profile().next().await.unwrap().unwrap();
        MediaUri::parse(&own.avatar.unwrap()).unwrap()
    }

    /// The first half of that: only the server has the picture.
    async fn uploads(&self, path: &Path) -> Avatar {
        let media = self.modules().await.media;
        media.upload_avatar(path, &MediaUse::Profile).await.unwrap()
    }

    /// The second half, with one picture right after the other.
    async fn takes(&self, uploaded: &[&Avatar]) {
        let profile = self.modules().await.profile;
        for avatar in uploaded.iter().copied().cloned() {
            profile.set_avatar(Some(avatar)).await.unwrap();
        }
    }

    /// Both, and the server goes away in between.
    async fn takes_picture_unheard(&self, world: &World, path: &Path) -> MediaUri {
        let avatar = self.uploads(path).await;
        world.server.set_reachable(false);
        self.takes(&[&avatar]).await;
        avatar.uri
    }

    /// Until others get to see the picture at `uri`, and this phone keeps that
    /// one alone.
    pub(super) async fn others_see_picture(&self, uri: Option<&MediaUri>) {
        let (matrix, user) = (self.login().device.matrix, self.user_id());
        let seen = uri.map(|uri| json!(uri));
        until(async || matrix.profile_field(&user, "avatar_url").await.unwrap() == seen).await;
        self.keeps_picture(uri).await;
    }

    /// Until this phone knows that the server keeps the file at `uri` for the
    /// account, and of no other.
    async fn keeps_picture(&self, uri: Option<&MediaUri>) {
        let archive = self.its_archive();
        let expected = uri.map(|uri| json!({ "uri": uri, "confirmed": true }));
        until(async || {
            let files = archive.records("profile", "picture/").await.unwrap();
            let files = files
                .iter()
                .map(|(_, file)| serde_json::from_slice::<Value>(file).unwrap());
            files.eq(expected.clone())
        })
        .await;
    }
}

/// Waits for something that happens in the background.
#[track_caller]
fn until(so: impl AsyncFn() -> bool) -> impl Future<Output = ()> {
    let caller = std::panic::Location::caller();
    async move {
        for _ in 0..2000 {
            if so().await {
                return;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("line {} waits for something that does not happen", caller.line());
    }
}

/// A file with a picture that is `shade` all over.
pub(super) fn picture(dir: &TempDir, shade: u8) -> PathBuf {
    let path = dir.path().join(format!("{shade}.png"));
    let mut encoder = png::Encoder::new(fs::File::create(&path).unwrap(), 8, 8);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[shade; 64]).unwrap();
    writer.finish().unwrap();
    path
}

fn at(uri: Option<&MediaUri>) -> Option<String> {
    uri.map(|uri| uri.as_str().to_owned())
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
    // The user changes their mind while the server hears of the first one.
    for name in ["爱", "爱丽丝"] {
        app.online.set_name(Some(name)).await.unwrap();
    }
    app.has_settled().await;
    app.others_see(Some("爱丽丝")).await;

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
    world.server.matrix().fix_profiles();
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

#[tokio::test]
async fn a_new_picture_shows_at_once_and_the_server_keeps_it() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (dir, server) = (tempfile::tempdir().unwrap(), world.server.matrix());
    let shown = app.picture();
    shown.is(None).await;
    app.online.set_name(Some("爱丽丝")).await.unwrap();
    let first = &app.takes_picture(&picture(&dir, 1)).await;
    shown.is(at(Some(first))).await;
    app.others_see_picture(Some(first)).await;
    // The user changes their mind while the server hears of the next one.
    let next = [
        app.uploads(&picture(&dir, 2)).await,
        app.uploads(&picture(&dir, 3)).await,
    ];
    app.takes(&next.each_ref()).await;
    let [second, third] = next.each_ref().map(|avatar| &avatar.uri);
    shown.is(at(Some(third))).await;
    app.others_see_picture(Some(third)).await;
    let are_there = |uris: [&MediaUri; 3]| uris.map(|uri| server.file_at(uri).is_some());
    assert_eq!(are_there([first, second, third]), [false, false, true]);
    // Others see none meanwhile that is gone.
    let asked = |what| server.file_requests().iter().position(|request| *request == what);
    let [second_claim, third_claim] = next.each_ref().map(|avatar| avatar.claim_id.clone());
    let kept = asked(FileRequest::Confirm(third_claim, None)).unwrap();
    assert!(asked(FileRequest::Release(second_claim)).unwrap() > kept);

    // It stays, and the phone asks for nothing more once it has noted all that.
    eventually(|| world.clock.pending_sleeps() == 1).await;
    let before = server.file_requests();
    time_goes_by(&world, 2 * DAY).await;
    let phone = app.close().await;
    let app = App::open(&world, phone).await;
    app.shows(Connection::Connected).await;
    app.others_see_picture(Some(third)).await;
    assert_eq!(are_there([first, second, third]), [false, false, true]);
    assert_eq!(server.file_requests(), before);
    app.picture().is(at(Some(third))).await;
    app.name().is(is("爱丽丝")).await;

    app.online.set_avatar(None).await.unwrap();
    app.picture().is(None).await;
    app.others_see_picture(None).await;
    assert_eq!(are_there([first, second, third]), [false; 3]);
    app.has_settled().await;
}

#[tokio::test]
async fn a_picture_that_does_not_get_there_changes_nothing() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let nobody = app.online.set_avatar(None).await.unwrap_err();
    assert_eq!(nobody.code, error::codes::NO_SESSION);
    world.log_in(&app.account, ALICE).await.unwrap();
    app.shows(Connection::Connected).await;
    let dir = tempfile::tempdir().unwrap();
    let first = &app.takes_picture(&picture(&dir, 1)).await;
    app.others_see_picture(Some(first)).await;

    let notes = dir.path().join("notes.txt");
    fs::write(&notes, "no picture").unwrap();
    let refused = app.online.set_avatar(Some(&notes)).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
    world.server.set_file_limits(0, 0);
    let refused = app.online.set_avatar(Some(&picture(&dir, 2))).await.unwrap_err();
    assert_eq!(refused.code, USIR_MEDIA_QUOTA_EXCEEDED);
    world.server.set_reachable(false);
    let refused = app.online.set_avatar(Some(&picture(&dir, 2))).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    app.picture().is(at(Some(first))).await;
    world.server.set_reachable(true);
    app.others_see_picture(Some(first)).await;
}

#[tokio::test]
async fn a_new_picture_goes_out_when_the_server_is_there() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let dir = tempfile::tempdir().unwrap();
    let first = &app.takes_picture(&picture(&dir, 1)).await;
    app.others_see_picture(Some(first)).await;

    let next = &app.takes_picture_unheard(&world, &picture(&dir, 2)).await;
    app.picture().is(at(Some(next))).await;
    // Also when the app is closed before that.
    let phone = app.close().await;
    let app = App::open(&world, phone).await;
    app.picture().is(at(Some(next))).await;
    app.shows(Connection::ServerUnreachable).await;
    let others_see = world.server.matrix().global_avatar(&app.user_id());
    assert_eq!(others_see, at(Some(first)));
    world.server.set_reachable(true);
    app.host.set_network(NetworkState::Cellular);
    app.others_see_picture(Some(next)).await;
    app.picture().is(at(Some(next))).await;
    assert_eq!(world.server.matrix().file_at(first), None);
}

/// The server does what the phone asks for, but one of its answers is lost.
#[tokio::test]
async fn the_phone_asks_again_what_the_server_did_not_answer() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (dir, server, user) = (tempfile::tempdir().unwrap(), world.server.matrix(), app.user_id());
    let mut last = app.uploads(&picture(&dir, 9)).await;
    app.takes(&[&last]).await;
    app.others_see_picture(Some(&last.uri)).await;
    // Only the sync waits for anything.
    let rests = || eventually(|| world.clock.pending_sleeps() == 1);
    let mut released = Vec::new();
    for answered in 0..3 {
        let next = app.uploads(&picture(&dir, answered)).await;
        rests().await;
        world.server.lose_answer_after(answered.into());
        app.takes(&[&next]).await;
        eventually(|| server.global_avatar(&user) == at(Some(&next.uri))).await;
        rests().await;
        // Its end says that the server is there.
        world.clock.advance(Duration::from_secs(30));
        app.others_see_picture(Some(&next.uri)).await;
        assert_eq!(server.file_at(&last.uri), None);
        let release = FileRequest::Release(last.claim_id);
        let asked = server.file_requests();
        released.push(asked.iter().filter(|request| **request == release).count());
        last = next;
    }
    // First it has the server show the new picture, then keep it.
    assert_eq!(released, [1, 1, 2]);
}

/// The server has no file any more that it could show then.
#[tokio::test]
async fn a_picture_that_waits_for_the_server_for_a_day_is_gone() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (dir, shown) = (tempfile::tempdir().unwrap(), app.picture());
    let networks = [NetworkState::Cellular, NetworkState::Wifi];
    for (has_one, network) in [false, true].into_iter().zip(networks) {
        let before = match has_one {
            true => Some(app.takes_picture(&picture(&dir, 1)).await),
            false => None,
        };
        let before = before.as_ref();
        app.others_see_picture(before).await;
        let late = &app.takes_picture_unheard(&world, &picture(&dir, 2)).await;
        shown.is(at(Some(late))).await;
        time_goes_by(&world, DAY).await;
        app.shows(Connection::ServerUnreachable).await;
        world.server.set_reachable(true);
        app.host.set_network(network);
        // The one from before comes back.
        shown.is(at(before)).await;
        app.others_see_picture(before).await;
        app.has_settled().await;
        let server = world.server.matrix();
        assert_eq!(server.file_at(late), None);
        assert!(before.is_none_or(|before| server.file_at(before).is_some()));
        app.shows(Connection::Connected).await;
    }
}

/// Another phone of the account has let go of the one from before, and this one
/// has not heard of that: what it knows is from an old backup.
#[tokio::test]
async fn only_a_picture_that_the_server_still_has_comes_back() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (dir, shown) = (tempfile::tempdir().unwrap(), app.picture());
    let first = app.uploads(&picture(&dir, 1)).await;
    app.takes(&[&first]).await;
    app.others_see_picture(Some(&first.uri)).await;
    app.has_settled().await;
    app.login().server.release_media(&first.claim_id).await.unwrap();

    let late = &app.takes_picture_unheard(&world, &picture(&dir, 2)).await;
    shown.is(at(Some(late))).await;
    time_goes_by(&world, DAY).await;
    world.server.set_reachable(true);
    app.host.set_network(NetworkState::Cellular);
    app.keeps_picture(None).await;
    shown.is(None).await;
    app.others_see_picture(None).await;
}

#[tokio::test]
async fn a_new_picture_does_not_stay_when_the_server_refuses_it() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (dir, shown) = (tempfile::tempdir().unwrap(), app.picture());
    let first = &app.takes_picture(&picture(&dir, 1)).await;
    app.others_see_picture(Some(first)).await;
    world.server.matrix().fix_profiles();
    let next = &app.takes_picture(&picture(&dir, 2)).await;
    app.has_settled().await;
    shown.is(at(Some(first))).await;
    app.others_see_picture(Some(first)).await;
    assert_eq!(world.server.matrix().file_at(next), None);
}

#[tokio::test]
async fn a_picture_from_before_the_login_does_not_go_out() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let (dir, shown, user) = (tempfile::tempdir().unwrap(), app.picture(), app.user_id());
    let first = &app.takes_picture(&picture(&dir, 1)).await;
    app.others_see_picture(Some(first)).await;
    let next = &app.takes_picture_unheard(&world, &picture(&dir, 2)).await;
    app.account.log_out(true).await.unwrap();
    shown.is(at(Some(next))).await;

    // The account goes on on another phone and gets another picture there.
    // Until it is back here the server has not kept the one for so long.
    time_goes_by(&world, DAY).await;
    world.server.set_reachable(true);
    let server = world.server.matrix();
    assert!(server.file_at(first).is_some() && server.file_at(next).is_none());
    let elsewhere = Some("mxc://fake.usir.test/elsewhere");
    server.set_global_avatar(&user, elsewhere).unwrap();
    world.log_in(&app.account, ALICE).await.unwrap();
    shown.is(elsewhere.map(ToOwned::to_owned)).await;
    app.keeps_picture(None).await;
    assert_eq!(server.file_at(first), None);
    assert_eq!(server.global_avatar(&user).as_deref(), elsewhere);
}
