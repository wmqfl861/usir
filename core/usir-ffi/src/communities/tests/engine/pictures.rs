// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures of a community and of the user in it, from a file of the app
//! to what every phone shows.

use std::fs;
use std::io::{Cursor, Read};

use tempfile::TempDir;
use usir_community::events::PROFILE;
use usir_media::bare::Bare;
use usir_media::picture::{Kind, Picture};
use usir_testkit::matrix::FileRequest;
use usir_types::MediaUri;
use usir_types::error::codes::NO_SESSION;
use usir_types::error_codes::{USIR_MEDIA_NOT_ALLOWED, USIR_MEDIA_TOO_LARGE};

use super::*;
use crate::api::app::UsirApp;

/// A photo of 33 by 21 pixels on its side, which says where it was taken.
const PHOTO: &[u8] = include_bytes!("../../../../../usir-media/tests/files/pictures/camera.jpg");

/// Writes `file` where the app puts what the user has chosen.
fn chosen(file: &[u8]) -> (TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chosen");
    fs::write(&path, file).unwrap();
    (dir, path.into_os_string().into_string().unwrap())
}

/// The picture in `file` as other phones keep it, with the same pixels.
fn kept(file: &[u8]) -> Vec<u8> {
    let mut kept = Vec::new();
    Bare::of(Cursor::new(file)).unwrap().read_to_end(&mut kept).unwrap();
    kept
}

fn picture(path: &str) -> CommunityChange {
    CommunityChange::Picture {
        path: Some(path.to_owned()),
    }
}

impl App {
    /// The picture at this address, as the pages of the app get it.
    async fn gets_picture(&self, uri: &str) -> Result<Vec<u8>, UsirError> {
        let app = UsirApp {
            core: self.phone.core.clone(),
        };
        app.picture(uri.to_owned(), 96).await
    }
}

impl World {
    /// Waits, while the time goes on, until the server is to keep this many
    /// pictures for good, and to delete this many.
    async fn until_settled(&self, kept: usize, deleted: usize) {
        let settled = async {
            loop {
                let requests = self.matrix.file_requests();
                let count = |of: fn(&FileRequest) -> bool| requests.iter().filter(|request| of(request)).count();
                let confirmed = count(|request| matches!(request, FileRequest::Confirm(_, Some(_))));
                let released = count(|request| matches!(request, FileRequest::Release(_)));
                assert!(confirmed <= kept && released <= deleted, "{requests:?}");
                if (confirmed, released) == (kept, deleted) {
                    return;
                }
                SystemClock.sleep(Duration::from_millis(5)).await;
            }
        };
        // By more at a time, what a phone has itself would take it too long.
        let settled = self.meanwhile(Duration::from_millis(100), settled);
        let settled = timeout(&SystemClock, Duration::from_secs(20), settled).await;
        settled.expect("the server does not hear of the pictures");
    }

    fn file_at(&self, uri: &str) -> Option<Vec<u8>> {
        let (_, file) = self.matrix.file_at(&MediaUri::parse(uri).unwrap())?;
        Some(file)
    }
}

#[tokio::test]
async fn pictures_come_from_a_file_of_the_app() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    bob.api.join_community(id.clone()).await.unwrap();
    let (hers, his) = (alice.opens(&id).await, bob.opens(&id).await);
    let (_dir, path) = chosen(PHOTO);

    assert_eq!(hers.change(picture(&path)).await.unwrap(), ChangeEffect::Applied);
    let view = bob.sees(&id, |view| view.avatar.is_some()).await;
    his.set_avatar(Some(path.clone())).await.unwrap();
    let own = bob.shows(&id).await.own_avatar;
    let mut people = List::of(members(&alice.phone.core, &named(&id).unwrap())).await;
    people.until(|all| all.iter().any(|member| member.avatar == own)).await;
    let (first, own) = (view.avatar.unwrap(), own.unwrap());
    for uri in [&first, &own] {
        let expected = Picture {
            kind: Kind::Jpeg,
            width: 21,
            height: 33,
        };
        assert_eq!(Picture::of(&world.file_at(uri).unwrap()), Some(expected));
    }
    world.until_settled(2, 0).await;

    // One that shows no more goes.
    hers.change(picture(&path)).await.unwrap();
    let is_another = |view: &CommunityView| view.avatar.as_ref().is_some_and(|avatar| *avatar != first);
    let second = bob.sees(&id, is_another).await.avatar.unwrap();
    his.set_avatar(None).await.unwrap();
    assert_eq!(bob.shows(&id).await.own_avatar, None);
    world.until_settled(3, 2).await;
    assert_eq!([&first, &own].map(|uri| world.file_at(uri)), [None, None]);
    assert!(world.file_at(&second).is_some());
}

/// Wherever that has them from.
#[tokio::test]
async fn the_app_gets_the_pictures_by_their_addresses() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    bob.api.join_community(id.clone()).await.unwrap();
    let (_dir, path) = chosen(PHOTO);
    alice.opens(&id).await.change(picture(&path)).await.unwrap();
    let uri = bob.sees(&id, |view| view.avatar.is_some()).await.avatar.unwrap();
    let file = world.file_at(&uri).unwrap();
    let asked = || world.matrix.files_asked_for().len();
    // The phone that has put it there has it already.
    assert!(alice.gets_picture(&uri).await.unwrap() == file);
    assert_eq!(asked(), 0);

    // The other one waits until it can reach the server.
    let step = Duration::from_millis(500);
    let mut connection = bob.phone.core.online.connection();
    world.server.set_reachable(false);
    let is_noticed = connection.wait_for(|now| *now == Connection::ServerUnreachable);
    drop(world.meanwhile(step, is_noticed).await.unwrap());
    let mut comes = Box::pin(bob.gets_picture(&uri));
    let waits = async {
        tokio::select! {
            it = &mut comes => panic!("{it:?}"),
            () = world.clock.sleep(Duration::from_mins(1)) => {}
        }
    };
    world.meanwhile(step, waits).await;
    world.server.set_reachable(true);
    let copy = world.meanwhile(step, comes).await.unwrap();
    assert!(copy == kept(&file));
    let before = asked();

    // What is no address leads nowhere.
    for (address, asks) in [
        ("https://hs1.usir.test/worm.png", 0),
        ("mxc://hs1.usir.test/../worm", 0),
        ("mxc://hs1.usir.test/worm", 1),
    ] {
        let error = bob.gets_picture(address).await.unwrap_err();
        assert_eq!((error.kind, &*error.code), (ErrorKind::NotFound, NOT_FOUND));
        assert_eq!(asked(), before + asks);
    }

    // Without a login there is what is here.
    bob.phone.auth.log_out(true).await.unwrap();
    assert!(bob.gets_picture(&uri).await.unwrap() == copy);
    let error = bob.gets_picture("mxc://hs1.usir.test/other").await.unwrap_err();
    assert_eq!((&*error.code, asked()), (NO_SESSION, before + 1));
}

/// The picture that the user has in a community from another phone. Nothing
/// else changes there when they take it away.
#[tokio::test]
async fn the_user_has_a_picture_from_another_phone() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会", JoinMode::Open).await;
    let (uri, name) = ("mxc://hs1.usir.test/worm", "群主");
    let profile = json!({ "v": 1, "displayname": name, "avatar_url": uri, "avatar_claim_id": "mc_1" });
    let (space, matrix) = (named(&id).unwrap().space_id, alice.modules().await.login.device.matrix);
    matrix.set_room_account_data(&space, PROFILE, profile).await.unwrap();
    let shown = |view: &CommunityView| (view.own_avatar.clone(), view.nickname.clone());
    let view = alice.sees(&id, |view| view.own_avatar.is_some()).await;
    assert_eq!(shown(&view), (Some(uri.to_owned()), Some(name.to_owned())));

    alice.opens(&id).await.set_avatar(None).await.unwrap();
    assert_eq!(shown(&alice.shows(&id).await), (None, Some(name.to_owned())));
}

#[tokio::test]
async fn the_user_hears_why_a_picture_does_not_work() {
    let world = World::new();
    let alice = App::of(&world, "alice").await;
    let id = alice.creates("读书会", JoinMode::Open).await;
    let page = alice.opens(&id).await;
    for file in [&b""[..], b"%PDF-1.7 and so on"] {
        let (_dir, path) = chosen(file);
        let refusals = [
            page.change(picture(&path)).await.unwrap_err(),
            page.set_avatar(Some(path)).await.unwrap_err(),
        ];
        for UsirError { kind, code, .. } in refusals {
            let unsupported = "USIR_COMMUNITY_PICTURE_UNSUPPORTED";
            assert_eq!((kind, &*code), (ErrorKind::InvalidInput, unsupported));
        }
    }
    assert_eq!(world.matrix.file_requests(), []);

    // It has nothing to do with the file.
    let (_dir, path) = chosen(PHOTO);
    for (kind, code) in [
        (ErrorKind::InvalidInput, USIR_MEDIA_TOO_LARGE),
        (ErrorKind::Forbidden, USIR_MEDIA_NOT_ALLOWED),
    ] {
        world.matrix.refuse_uploads([UsirError::new(kind, code, "no")]);
        let refused = page.set_avatar(Some(path.clone())).await.unwrap_err();
        assert_eq!((refused.kind, &*refused.code), (kind, code));
    }
    let view = alice.shows(&id).await;
    assert_eq!((view.avatar, view.own_avatar), (None, None));
}

/// Then the server need not have the file.
#[tokio::test]
async fn nobody_uploads_a_picture_that_they_may_not_show() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    bob.api.join_community(id.clone()).await.unwrap();
    let (page, (_dir, path)) = (bob.opens(&id).await, chosen(PHOTO));
    let refused = page.change(picture(&path)).await.unwrap_err();
    assert_eq!(refused.code, M_FORBIDDEN);
    bob.api.leave_community(id).await.unwrap();
    let refused = page.set_avatar(Some(path)).await.unwrap_err();
    assert_eq!(refused.code, M_FORBIDDEN);
    assert_eq!(world.matrix.file_requests(), []);
}

/// Nobody can tell which of them the phone has got there, so all of them go
/// with it. The app gets the others anew.
#[tokio::test]
async fn the_kept_pictures_go_with_a_community_that_the_user_deletes() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    bob.api.join_community(id.clone()).await.unwrap();
    let (_dir, path) = chosen(PHOTO);
    alice.opens(&id).await.change(picture(&path)).await.unwrap();
    let uri = bob.sees(&id, |view| view.avatar.is_some()).await.avatar.unwrap();
    let archive = bob.modules().await.archive;
    let is_kept = async || archive.copied_file(&format!("picture/{uri}")).await.unwrap().is_some();
    bob.gets_picture(&uri).await.unwrap();
    bob.api.leave_community(id.clone()).await.unwrap();
    assert!(is_kept().await);
    bob.api.forget_community(id).await.unwrap();
    assert!(!is_kept().await);
    bob.gets_picture(&uri).await.unwrap();
    assert_eq!(world.matrix.files_asked_for().len(), 2);
}
