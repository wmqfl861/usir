// SPDX-License-Identifier: AGPL-3.0-only

//! The settings, from what the app calls to what it shows.

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_media::picture::{Kind, Picture};
use usir_types::ErrorKind;
use usir_types::error_codes::USIR_MEDIA_NOT_ALLOWED;

use super::*;
use crate::api::app::UsirApp;
use crate::api::settings::{AppLanguage, NotificationContent, OwnProfile, Settings, SettingsApi};

/// A photo of 33 by 21 pixels on its side.
const PHOTO: &[u8] = include_bytes!("../../../../usir-media/tests/files/pictures/camera.jpg");

/// Waits until `shown` brings `expected`.
pub(super) async fn shows<T: PartialEq + std::fmt::Debug>(shown: &mut BoxStream<'static, T>, expected: T) {
    let is_there = async { while shown.next().await.expect("more to come") != expected {} };
    let limit = SystemClock.sleep(Duration::from_secs(10));
    tokio::select! {
        () = is_there => {}
        () = limit => panic!("{expected:?} does not come"),
    }
}

#[tokio::test]
async fn the_app_sets_and_shows_the_settings() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SettingsApi::new(phone.core.clone());
    let settings = phone.core.online.settings(&phone.core.phone_file);
    let mut shown = settings.map(Settings::from).boxed();
    let first = Settings {
        never_server: false,
        hide_ip: false,
        accept_nudges: true,
        requests_from_communities: true,
        notification_content: NotificationContent::NameOnly,
        language: None,
        app_lock: false,
    };
    shows(&mut shown, first.clone()).await;
    api.set_language(Some(AppLanguage::ChineseSimplified)).await.unwrap();
    api.set_app_lock(true).await.unwrap();
    let of_the_phone = Settings {
        language: Some(AppLanguage::ChineseSimplified),
        app_lock: true,
        ..first
    };
    shows(&mut shown, of_the_phone.clone()).await;
    assert_eq!(
        api.set_never_server(true).await.unwrap_err().code,
        usir_types::error::codes::NO_SESSION
    );

    phone.log_in(&world, "alice@mail.test").await;
    let mut now = of_the_phone;
    now.never_server = true;
    api.set_never_server(true).await.unwrap();
    shows(&mut shown, now.clone()).await;
    now.hide_ip = true;
    api.set_hide_ip(true).await.unwrap();
    shows(&mut shown, now.clone()).await;
    now.accept_nudges = false;
    api.set_accept_nudges(false).await.unwrap();
    shows(&mut shown, now.clone()).await;
    now.requests_from_communities = false;
    api.set_requests_from_communities(false).await.unwrap();
    shows(&mut shown, now.clone()).await;
    now.notification_content = NotificationContent::SenderAndText;
    api.set_notification_content(NotificationContent::SenderAndText)
        .await
        .unwrap();
    shows(&mut shown, now.clone()).await;
    now.language = Some(AppLanguage::English);
    api.set_language(Some(AppLanguage::English)).await.unwrap();
    shows(&mut shown, now).await;
}

#[tokio::test]
async fn the_app_sets_and_shows_the_name() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SettingsApi::new(phone.core.clone());
    let own = phone.core.online.own_profile();
    let mut shown = own.map(|own| own.map(OwnProfile::from)).boxed();
    shows(&mut shown, None).await;
    phone.log_in(&world, "alice@mail.test").await;
    let user_id = phone.core.account.state().account.unwrap().user_id;
    let named = |name: Option<&str>| {
        Some(OwnProfile {
            user_id: user_id.as_str().to_owned(),
            name: name.map(ToOwned::to_owned),
            avatar: None,
        })
    };
    shows(&mut shown, named(None)).await;
    api.set_name(Some("爱丽丝".to_owned())).await.unwrap();
    shows(&mut shown, named(Some("爱丽丝"))).await;
    api.set_name(None).await.unwrap();
    shows(&mut shown, named(None)).await;
}

#[tokio::test]
async fn the_app_sets_and_shows_the_picture() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SettingsApi::new(phone.core.clone());
    phone.log_in(&world, "alice@mail.test").await;
    let own = phone.core.online.own_profile();
    let mut shown = own.map(|own| own.unwrap().avatar.is_some()).boxed();
    shows(&mut shown, false).await;
    let dir = tempfile::tempdir().unwrap();
    let chosen = |file: &[u8]| {
        let path = dir.path().join("chosen");
        std::fs::write(&path, file).unwrap();
        Some(path.into_os_string().into_string().unwrap())
    };
    for file in [&b""[..], b"%PDF-1.7 and so on"] {
        let refused = api.set_avatar(chosen(file)).await.unwrap_err();
        let unsupported = "USIR_SETTINGS_PICTURE_UNSUPPORTED";
        assert_eq!((refused.kind, &*refused.code), (ErrorKind::InvalidInput, unsupported));
    }
    let not_allowed = UsirError::new(ErrorKind::Forbidden, USIR_MEDIA_NOT_ALLOWED, "no");
    world.matrix.refuse_uploads([not_allowed.clone()]);
    assert_eq!(api.set_avatar(chosen(PHOTO)).await.unwrap_err(), not_allowed);
    let own = async || phone.core.online.own_profile().next().await.unwrap().unwrap();
    assert_eq!(own().await.avatar, None);

    api.set_avatar(chosen(PHOTO)).await.unwrap();
    shows(&mut shown, true).await;
    let app = UsirApp {
        core: phone.core.clone(),
    };
    let picture = app.picture(own().await.avatar.unwrap(), 96).await.unwrap();
    // Upright, as it was taken.
    let upright = Picture {
        kind: Kind::Jpeg,
        width: 21,
        height: 33,
    };
    assert_eq!(Picture::of(&picture), Some(upright));
    api.set_avatar(None).await.unwrap();
    shows(&mut shown, false).await;
}

#[tokio::test]
async fn an_announcement_is_read_once_the_app_says_so() {
    let world = World::new();
    let announcement = |id: &str| server_api::Announcement {
        id: id.to_owned(),
        updated: Timestamp::from_millis(7),
        title: None,
        body: "Text".to_owned(),
        language: None,
    };
    world
        .server
        .set_info(|info| info.announcements = vec![announcement("new"), announcement("old")]);
    let phone = world.phone().await;
    let api = SettingsApi::new(phone.core.clone());
    let unread = |server: Option<auth::ServerInfo>| -> Vec<bool> {
        let announcements = server.map(|server| server.announcements).unwrap_or_default();
        announcements.iter().map(|announcement| announcement.unread).collect()
    };
    let says = phone.core.online.server_info();
    let mut shown = says.map(move |server| unread(server.map(Into::into))).boxed();
    phone.log_in(&world, "alice@mail.test").await;
    shows(&mut shown, vec![true, true]).await;
    api.mark_announcement_read("old".to_owned(), 7).await.unwrap();
    shows(&mut shown, vec![true, false]).await;
}
