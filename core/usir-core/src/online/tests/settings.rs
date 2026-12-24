// SPDX-License-Identifier: AGPL-3.0-only

//! The settings of the account and of the phone, and what the user has seen
//! of the server's announcements.

use futures::Stream;
use serde_json::Value;
use usir_dm::codes::NO_RELAY;
use usir_types::server_api::Announcement;
use usir_types::{Archive, ErrorKind, Timestamp, error};

use super::*;
use crate::phone_file::{Language, PhoneFile, PhoneSettings};

/// The last that a stream has brought.
pub(super) struct Shown<T>(Arc<Mutex<Option<T>>>);

impl<T: Clone + PartialEq + std::fmt::Debug + Send + 'static> Shown<T> {
    pub(super) fn of(mut stream: impl Stream<Item = T> + Send + Unpin + 'static) -> Self {
        let last = Arc::new(Mutex::new(None));
        let shown = Arc::clone(&last);
        tokio::spawn(async move {
            while let Some(now) = stream.next().await {
                *shown.lock().unwrap() = Some(now);
            }
        });
        Self(last)
    }

    #[track_caller]
    pub(super) fn is(&self, expected: T) -> impl Future<Output = ()> {
        let last = Arc::clone(&self.0);
        eventually(move || last.lock().unwrap().as_ref() == Some(&expected))
    }
}

/// What the archive of the account has under `key`.
async fn written(app: &App, key: &str) -> Option<Value> {
    let archive = app.account.state().archive.unwrap();
    archive.setting(key).await.unwrap()
}

#[tokio::test]
async fn settings_stay_with_the_account_and_with_the_phone() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let file = PhoneFile::open(app.phone.dir.path()).await.unwrap();
    let shown = Shown::of(app.online.settings(&file));
    let first = Settings {
        account: AccountSettings::default(),
        phone: PhoneSettings::default(),
    };
    shown.is(first).await;

    // Without an account there are those of the phone.
    file.set_language(Some(Language::English)).await.unwrap();
    let english = PhoneSettings {
        language: Some(Language::English),
        app_lock: false,
    };
    shown
        .is(Settings {
            phone: english,
            ..first
        })
        .await;
    let nobody = app.online.set(AccountSetting::NeverServer(true)).await.unwrap_err();
    assert_eq!(nobody.code, error::codes::NO_SESSION);

    world.log_in(&app.account, ALICE).await.unwrap();
    for setting in [
        AccountSetting::NeverServer(true),
        AccountSetting::HideIp(true),
        AccountSetting::AcceptNudges(false),
        AccountSetting::RequestsFromCommunities(false),
        AccountSetting::NotificationContent(NotificationContent::SenderAndText),
    ] {
        app.online.set(setting).await.unwrap();
    }
    let changed = Settings {
        account: AccountSettings {
            never_server: true,
            hide_ip: true,
            accept_nudges: false,
            requests_from_communities: false,
            notification_content: NotificationContent::SenderAndText,
        },
        phone: english,
    };
    shown.is(changed).await;
    // A backup file takes them to other versions of the app.
    for (key, value) in [
        ("privacy.never_use_server", json!(true)),
        ("privacy.hide_ip", json!(true)),
        ("privacy.accept_nudges", json!(false)),
        ("privacy.requests_from_communities", json!(false)),
        ("privacy.notification_content", json!("sender_and_text")),
    ] {
        assert_eq!(written(&app, key).await, Some(value), "{key}");
    }

    // The app is closed and opened again.
    let app = App::open(&world, app.close().await).await;
    let file = PhoneFile::open(app.phone.dir.path()).await.unwrap();
    let shown = Shown::of(app.online.settings(&file));
    shown.is(changed).await;
    let content = AccountSetting::NotificationContent(NotificationContent::NameOnly);
    app.online.set(content).await.unwrap();
    file.set_app_lock(true).await.unwrap();
    let locked = Settings {
        account: AccountSettings {
            notification_content: NotificationContent::NameOnly,
            ..changed.account
        },
        phone: PhoneSettings {
            app_lock: true,
            ..english
        },
    };
    shown.is(locked).await;

    // Once nobody is logged in, they show and stay as they are.
    app.account.log_out(true).await.unwrap();
    let over = app.online.set(AccountSetting::NeverServer(false)).await.unwrap_err();
    assert_eq!(over.code, error::codes::NO_SESSION);
    all_rest().await;
    shown.is(locked).await;
    app.account.log_out(false).await.unwrap();
    shown
        .is(Settings {
            account: first.account,
            ..locked
        })
        .await;
}

#[tokio::test]
async fn what_a_newer_app_has_written_is_as_at_first() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let file = PhoneFile::open(app.phone.dir.path()).await.unwrap();
    let shown = Shown::of(app.online.settings(&file));
    app.online.set(AccountSetting::NeverServer(true)).await.unwrap();
    let archive = app.account.state().archive.unwrap();
    let newer = [
        ("privacy.notification_content", json!("nothing_at_all")),
        ("privacy.hide_ip", json!({ "from": 3 })),
    ];
    let newer = newer.map(|(key, value)| usir_types::archive::Mutation::SetSetting {
        key: key.to_owned(),
        value: Some(value),
    });
    archive.commit(newer.into()).await.unwrap();
    let account = AccountSettings {
        never_server: true,
        ..AccountSettings::default()
    };
    shown
        .is(Settings {
            account,
            phone: PhoneSettings::default(),
        })
        .await;
}

#[tokio::test]
async fn hiding_the_address_needs_a_relay() {
    let world = World::new();
    world.server.set_info(|info| info.relay_available = false);
    let app = App::of_alice(&world).await;
    let mut server = app.online.server_info();
    while server.next().await.unwrap().is_none() {}
    let refused = app.online.set(AccountSetting::HideIp(true)).await.unwrap_err();
    assert_eq!((refused.kind, refused.code.as_str()), (ErrorKind::Forbidden, NO_RELAY));
    assert_eq!(written(&app, "privacy.hide_ip").await, None);
    // It was turned on on another server, and a backup brought it here.
    app.online.set(AccountSetting::HideIp(false)).await.unwrap();
    assert_eq!(written(&app, "privacy.hide_ip").await, Some(json!(false)));
}

fn announcement(id: &str, updated: i64) -> Announcement {
    Announcement {
        id: id.to_owned(),
        updated: Timestamp::from_millis(updated),
        title: None,
        body: "Text".to_owned(),
        language: None,
    }
}

impl App {
    /// Follows which announcements the user has not seen.
    fn news(&self) -> Shown<Vec<String>> {
        Shown::of(self.online.server_info().map(|server| {
            let Some(server) = server else { return Vec::new() };
            let unread = server.info.announcements.iter().filter(|now| server.is_unread(now));
            unread.map(|now| now.id.clone()).collect()
        }))
    }

    async fn sees(&self, id: &str, updated: i64) {
        let updated = Timestamp::from_millis(updated);
        self.online.mark_seen(id, updated).await.unwrap();
    }
}

#[tokio::test]
async fn an_announcement_is_news_until_the_user_has_seen_it() {
    let world = World::new();
    let say = |announcements: &[(&str, i64)]| {
        let announcements = announcements.iter().map(|(id, updated)| announcement(id, *updated));
        let announcements = announcements.collect();
        world.server.set_info(|info| info.announcements = announcements);
    };
    say(&[("three", 3), ("two", 2), ("one", 1)]);
    let app = App::of_alice(&world).await;
    let news = app.news();
    let are = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    news.is(are(&["three", "two", "one"])).await;

    // Both at once, as the app does with all that it has shown.
    tokio::join!(app.sees("three", 3), app.sees("one", 1));
    news.is(are(&["two"])).await;
    // Not as it is now, and one that is not there.
    app.sees("two", 1).await;
    app.sees("four", 4).await;
    all_rest().await;
    news.is(are(&["two"])).await;
    let seen = "device.read_announcements";
    assert_eq!(written(&app, seen).await, Some(json!({ "three": 3, "one": 1 })));

    // The operator changes one and takes another one away.
    say(&[("three", 30), ("two", 2)]);
    let app = App::open(&world, app.close().await).await;
    let news = app.news();
    news.is(are(&["three", "two"])).await;
    app.sees("three", 30).await;
    news.is(are(&["two"])).await;
    assert_eq!(written(&app, seen).await, Some(json!({ "three": 30 })));

    // It stays seen when nobody is logged in, and nothing can be added.
    app.account.log_out(true).await.unwrap();
    let two = app.online.mark_seen("two", Timestamp::from_millis(2)).await;
    assert_eq!(two.unwrap_err().code, error::codes::NO_SESSION);
    all_rest().await;
    news.is(are(&["two"])).await;
}
