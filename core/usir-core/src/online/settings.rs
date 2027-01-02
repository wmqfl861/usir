// SPDX-License-Identifier: AGPL-3.0-only

//! The settings. Those of the account are in its archive, where the modules
//! that go by them read them for themselves; here they are shown and written.
//! Those of the phone are in a file of their own ([`PhoneFile`]).

use std::collections::BTreeMap;
use std::future::ready;
use std::sync::Arc;

use futures::StreamExt;
use futures::stream::{BoxStream, once};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_dm::codes::NO_RELAY;
use usir_dm::engine::{ACCEPT_NUDGES, COMMUNITY_REQUESTS, HIDE_IP, NEVER_SERVER};
use usir_store::SqlArchive;
use usir_types::archive::{ArchiveChange, Mutation};
use usir_types::server_api::Announcement;
use usir_types::{Archive, ErrorKind, Result, Timestamp, UsirError};

use super::Online;
use super::present::{changes_only, together, values};
use crate::phone_file::{PhoneFile, PhoneSettings};

/// What notifications show, a [`NotificationContent`] by its name.
const NOTIFICATION_CONTENT: &str = "privacy.notification_content";
/// The announcements that the user has seen ([`Seen`]).
const SEEN: &str = "device.read_announcements";

/// The settings that [`AccountSettings`] consists of.
const OF_THE_ACCOUNT: &[&str] = &[
    NEVER_SERVER,
    HIDE_IP,
    ACCEPT_NUDGES,
    COMMUNITY_REQUESTS,
    NOTIFICATION_CONTENT,
];

/// All settings (C1 `Settings`, where each one is explained).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Those of the account; without one as they are at first.
    pub account: AccountSettings,
    /// Those of the phone.
    pub phone: PhoneSettings,
}

/// The settings of an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountSettings {
    /// "Never through the server", for private chats without a choice of
    /// their own.
    pub never_server: bool,
    /// "Hide IP", for private chats without a choice of their own.
    pub hide_ip: bool,
    /// The peers of private chats may ask this account to come online.
    pub accept_nudges: bool,
    /// Members of the same communities may send requests.
    pub requests_from_communities: bool,
    /// What notifications show.
    pub notification_content: NotificationContent,
}

impl Default for AccountSettings {
    /// Until the user changes them.
    fn default() -> Self {
        Self {
            never_server: false,
            hide_ip: false,
            accept_nudges: true,
            requests_from_communities: true,
            notification_content: NotificationContent::NameOnly,
        }
    }
}

impl AccountSettings {
    /// Those in `archive` now, for whoever does not follow them. One that
    /// cannot be read is as at first.
    pub async fn read(archive: &dyn Archive) -> Self {
        let first = Self::default();
        let is_on = async |key, at_first| setting(archive, key).await.unwrap_or(at_first);
        Self {
            never_server: is_on(NEVER_SERVER, first.never_server).await,
            hide_ip: is_on(HIDE_IP, first.hide_ip).await,
            accept_nudges: is_on(ACCEPT_NUDGES, first.accept_nudges).await,
            requests_from_communities: is_on(COMMUNITY_REQUESTS, first.requests_from_communities).await,
            notification_content: setting(archive, NOTIFICATION_CONTENT)
                .await
                .unwrap_or(first.notification_content),
        }
    }
}

/// What the notification of a message shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationContent {
    /// The name of the chat or channel only.
    NameOnly,
    /// Also who sent the message and how it begins.
    SenderAndText,
}

/// A setting of the account, and what it is to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountSetting {
    /// [`AccountSettings::never_server`].
    NeverServer(bool),
    /// [`AccountSettings::hide_ip`].
    HideIp(bool),
    /// [`AccountSettings::accept_nudges`].
    AcceptNudges(bool),
    /// [`AccountSettings::requests_from_communities`].
    RequestsFromCommunities(bool),
    /// [`AccountSettings::notification_content`].
    NotificationContent(NotificationContent),
}

impl AccountSetting {
    /// How the archive has it, and a backup file as well: another version of
    /// the app has to understand it.
    fn into_mutation(self) -> Mutation {
        let (key, value) = match self {
            Self::NeverServer(on) => (NEVER_SERVER, json!(on)),
            Self::HideIp(on) => (HIDE_IP, json!(on)),
            Self::AcceptNudges(on) => (ACCEPT_NUDGES, json!(on)),
            Self::RequestsFromCommunities(on) => (COMMUNITY_REQUESTS, json!(on)),
            Self::NotificationContent(content) => (NOTIFICATION_CONTENT, json!(content)),
        };
        set(key, value)
    }
}

/// The announcements that the user has seen: when each, by its ID, was last
/// changed at the time.
pub(super) type Seen = BTreeMap<String, Timestamp>;

impl Online {
    /// The settings of the account and those in `phone`: how they are now,
    /// then every change.
    pub fn settings(&self, phone: &PhoneFile) -> BoxStream<'static, Settings> {
        let account = self.follow(|present| match present.archive() {
            Some(archive) => whenever_set(archive, OF_THE_ACCOUNT, account_settings),
            None => once(ready(AccountSettings::default())).boxed(),
        });
        let both = together(account, values(phone.follow()));
        changes_only(both.map(|(account, phone)| Settings { account, phone }).boxed())
    }

    /// Changes a setting of the account. "Hide IP" cannot be turned on when
    /// the account's server is known to have no relay
    /// ([`NO_RELAY`](usir_dm::codes::NO_RELAY)). Otherwise this fails as
    /// [`Self::with`] does, and when the archive does.
    pub async fn set(&self, setting: AccountSetting) -> Result<()> {
        let change = |modules: super::Modules| async move {
            let server = modules.server_info.borrow().clone();
            if setting == AccountSetting::HideIp(true) && server.is_some_and(|server| !server.relay_available) {
                return Err(UsirError::new(
                    ErrorKind::Forbidden,
                    NO_RELAY,
                    "the server of the account has no relay",
                ));
            }
            modules.archive.commit(vec![setting.into_mutation()]).await.map(drop)
        };
        self.with(change).await
    }

    /// The user has seen the announcement `id` of the account's server as it
    /// was at `updated`. Nothing happens when it is gone, or another one by
    /// now. Fails as [`Self::with`] does, and when the archive does.
    pub async fn mark_seen(&self, id: &str, updated: Timestamp) -> Result<()> {
        let _marking = self.marking.lock().await;
        let mark = |modules: super::Modules| async move {
            let server = modules.server_info.borrow().clone();
            let there = server.map(|server| server.announcements).unwrap_or_default();
            let is_the_one = |now: &Announcement| now.id == id && now.updated == updated;
            if !there.iter().any(is_the_one) {
                return Ok(());
            }
            let mut seen = seen(modules.archive.clone()).await;
            seen.insert(id.to_owned(), updated);
            // Not one more for each that there ever was.
            seen.retain(|id, _| there.iter().any(|now| now.id == *id));
            modules.archive.commit(vec![set(SEEN, json!(seen))]).await.map(drop)
        };
        self.with(mark).await
    }
}

pub(super) fn set(key: &str, value: Value) -> Mutation {
    Mutation::SetSetting {
        key: key.to_owned(),
        value: Some(value),
    }
}

/// What `read` finds in `archive`: now, and whenever one of the settings
/// `keys` changes.
pub(super) fn whenever_set<T, F>(
    archive: &Arc<SqlArchive>,
    keys: &'static [&'static str],
    read: fn(Arc<SqlArchive>) -> F,
) -> BoxStream<'static, T>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let is_one = |change: &ArchiveChange| match change {
        ArchiveChange::SettingChanged { key } => keys.contains(&key.as_str()),
        _ => false,
    };
    let changes = archive.changes();
    let changes = changes.filter(move |changes| ready(changes.iter().any(is_one)));
    let archive = archive.clone();
    once(ready(()))
        .chain(changes.map(drop))
        .then(move |()| read(archive.clone()))
        .boxed()
}

/// The setting `key`; `None` where the user has not set it, or a newer version
/// of the app has written something that this one does not know.
pub(super) async fn setting<T: for<'de> Deserialize<'de>>(archive: &dyn Archive, key: &str) -> Option<T> {
    let value = archive.setting(key).await.ok()??;
    serde_json::from_value(value).ok()
}

async fn account_settings(archive: Arc<SqlArchive>) -> AccountSettings {
    AccountSettings::read(&*archive).await
}

/// The announcements that the user has seen, now and whenever there are more.
pub(super) fn all_seen(archive: &Arc<SqlArchive>) -> BoxStream<'static, Seen> {
    whenever_set(archive, &[SEEN], seen)
}

async fn seen(archive: Arc<SqlArchive>) -> Seen {
    setting(&*archive, SEEN).await.unwrap_or_default()
}
