// SPDX-License-Identifier: AGPL-3.0-only

//! The settings, from what the app calls to what it shows.

use futures::StreamExt;
use futures::stream::BoxStream;

use super::*;
use crate::api::settings::{AppLanguage, NotificationContent, Settings, SettingsApi};

/// Waits until `shown` brings `expected`.
async fn shows<T: PartialEq + std::fmt::Debug>(shown: &mut BoxStream<'static, T>, expected: T) {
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
