// SPDX-License-Identifier: AGPL-3.0-only

//! [`SettingsApi`]: Profile, language, notification settings, privacy settings, the default delivery settings of private chats, the account's server, and storage usage and cleanup.
//!
//! Defined and implemented by WP3, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # Where the settings are
//!
//! On this phone only. No server learns them, except where it has to do its
//! part: whether others may ask this account to come online is a push rule,
//! too. Those of the account are in its archive, where their names begin
//! with `privacy.` when a backup file or a new phone gets them, and with
//! `device.` when they stay on this phone. The language and the app lock
//! belong to the phone: they are in a small file of their own, as there is
//! no archive without an account, and logging out keeps them.
//!
//! | Setting | Name | Value |
//! | --- | --- | --- |
//! | [`Settings::never_server`] | `privacy.never_use_server` | a boolean |
//! | [`Settings::hide_ip`] | `privacy.hide_ip` | a boolean |
//! | [`Settings::accept_nudges`] | `privacy.accept_nudges` | a boolean |
//! | [`Settings::requests_from_communities`] | `privacy.requests_from_communities` | a boolean |
//! | [`Settings::notification_content`] | `privacy.notification_content` | `name_only` or `sender_and_text` |
//! | `AuthApi::login_identity` | `device.login_identity` | |
//! | `Announcement::unread` | `device.read_announcements` | the ones that the user has seen: the time of each by its ID |
//! | `NoticeKind::ReportDecided` | `device.read_report_decision` | the time of the latest decision that the user has seen |
//! | [`Settings::language`] | not in the archive | |
//! | [`Settings::app_lock`] | not in the archive | |
//!
//! What a newer version of the app has written there and this one does not
//! know counts as not set.
//!
//! Settings that other modules define are functions of theirs, such as
//! those of one private chat in [`crate::api::chats`], blocked accounts
//! there, too, and how notifications arrive in [`crate::api::push`].
//!
//! # Error codes
//!
//! Besides those of every module (`USIR_CLIENT_*`; `USIR_CLIENT_NO_SESSION`
//! where the account of this phone cannot be used):
//!
//! - `USIR_CHAT_NO_RELAY` (`Forbidden`): "hide IP" needs a relay of the
//!   account's server, and it has none.
//! - `USIR_SETTINGS_PICTURE_UNSUPPORTED` (`InvalidInput`): the file is no
//!   picture, or one of a kind that this app does not know.
//!
//! The functions with a stream never fail.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use futures::StreamExt;
use usir_core::online::AccountSetting;
use usir_types::{Timestamp, UsirError};

use crate::api::auth::ServerInfo;
use crate::api::task::TaskHandle;
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::{settings, storage};

/// The settings of the account and of this phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// "Never through the server" for every private chat that has no choice
    /// of its own (`ChatsApi::set_never_server`). Off at first.
    pub never_server: bool,
    /// "Hide IP" for every private chat that has no choice of its own
    /// (`ChatsApi::set_hide_ip`). Off at first.
    pub hide_ip: bool,
    /// Whether the peers of private chats may ask this account to come
    /// online (`ChatsApi::nudge`), which reaches it as a notification without
    /// any content. On at first.
    pub accept_nudges: bool,
    /// Whether members of the same communities may send this account
    /// requests for a private chat; if not, this phone declines them without
    /// a word. Requests by link or QR code come in either way. On at first.
    pub requests_from_communities: bool,
    /// What notifications show. [`NotificationContent::NameOnly`] at first.
    pub notification_content: NotificationContent,
    /// The language of the app; `None` follows the phone, as at first.
    pub language: Option<AppLanguage>,
    /// Whether the app asks for this phone's screen lock when it opens and
    /// when it comes back from the background. The app does the asking; the
    /// core library only remembers it. Off at first.
    pub app_lock: bool,
}

/// What the notification of a message shows, on the lock screen, too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationContent {
    /// The name of the chat or channel only.
    NameOnly,
    /// Also who sent the message and how it begins.
    SenderAndText,
}

/// The languages of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppLanguage {
    /// Simplified Chinese.
    ChineseSimplified,
    /// English.
    English,
}

/// The profile of this account, which everyone sees who knows its ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnProfile {
    /// The account; opaque.
    pub user_id: String,
    /// Its name, if it has one. A key identity has none at first, nor a
    /// picture: it stands for nobody until the user wants it to.
    pub name: Option<String>,
    /// Its picture, an `mxc://` URI for `UsirApp::picture`.
    pub avatar: Option<String>,
}

/// What takes up space on this phone. Nothing of it is ever deleted unless
/// the user says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageUse {
    /// The messages and everything that belongs to them except pictures,
    /// videos and files, in bytes: voice messages, the small versions of
    /// images, the communities, and the keys. What was deleted can take a
    /// moment until it is not among them any more.
    pub messages_bytes: i64,
    /// The conversations that have pictures, videos or files here, the one
    /// with the most first.
    pub conversations: Vec<ConversationStorage>,
    /// Copies of what the server has, such as the pictures of communities
    /// and people, in bytes. They come back when they are needed.
    pub cache_bytes: i64,
}

/// What the pictures and files of one conversation take up, those of which
/// only a part has come so far included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationStorage {
    /// Opaque, for [`SettingsApi::clear_files`].
    pub conversation_id: String,
    /// What it is.
    pub kind: StoredKind,
    /// The peer's name or the channel's.
    pub name: Option<String>,
    /// The community of a channel, by name.
    pub community_name: Option<String>,
    /// Pictures and videos, in bytes.
    pub pictures_bytes: i64,
    /// Other files, in bytes. Voice messages are not among them: they count
    /// as messages.
    pub files_bytes: i64,
}

/// What a [`ConversationStorage`] is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredKind {
    /// A private chat.
    Chat,
    /// A channel of a community.
    Channel,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct SettingsApi {
    core: Arc<Core>,
}

impl SettingsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// The settings: how they are now first, then every change. Without an
    /// account those of the account are as they are at first.
    pub fn settings(&self, sink: StreamSink<Settings>) -> Result<(), UsirError> {
        let settings = self.core.online.settings(&self.core.phone_file);
        self.core.forward(settings.map(Into::into), sink);
        Ok(())
    }

    /// Sets [`Settings::never_server`]. The app says next to it what it
    /// means: no server keeps the messages, which wait on this phone while
    /// the peer is offline; the server still takes part in logging in, in
    /// bringing the two phones together and in asking the peer to come
    /// online; and when they do not reach each other directly, or with "hide
    /// IP" on, a relay passes the messages on and keeps nothing.
    pub async fn set_never_server(&self, value: bool) -> Result<(), UsirError> {
        self.core.online.set(AccountSetting::NeverServer(value)).await
    }

    /// Sets [`Settings::hide_ip`]. The app says next to it what it means: a
    /// direct connection shows each phone's address to the other, and with
    /// this on, messages go through a relay instead, or through the server.
    /// Turning it on fails with `USIR_CHAT_NO_RELAY`.
    pub async fn set_hide_ip(&self, value: bool) -> Result<(), UsirError> {
        self.core.online.set(AccountSetting::HideIp(value)).await
    }

    /// Sets [`Settings::accept_nudges`]. It holds on this phone at once, also
    /// without a network. The server, which wakes the phone for the reminders
    /// by a push rule, hears of it as soon as there is one; until then some
    /// can still come.
    pub async fn set_accept_nudges(&self, value: bool) -> Result<(), UsirError> {
        self.core.online.set(AccountSetting::AcceptNudges(value)).await
    }

    /// Sets [`Settings::requests_from_communities`].
    pub async fn set_requests_from_communities(&self, value: bool) -> Result<(), UsirError> {
        let setting = AccountSetting::RequestsFromCommunities(value);
        self.core.online.set(setting).await
    }

    /// Sets [`Settings::notification_content`].
    pub async fn set_notification_content(&self, value: NotificationContent) -> Result<(), UsirError> {
        let setting = AccountSetting::NotificationContent(value.into());
        self.core.online.set(setting).await
    }

    /// Sets [`Settings::language`], with or without an account.
    pub async fn set_language(&self, value: Option<AppLanguage>) -> Result<(), UsirError> {
        self.core.phone_file.set_language(value.map(Into::into)).await
    }

    /// Sets [`Settings::app_lock`], with or without an account. The app has
    /// the user unlock before it turns the lock on or off.
    pub async fn set_app_lock(&self, value: bool) -> Result<(), UsirError> {
        self.core.phone_file.set_app_lock(value).await
    }

    /// This account's own profile: what this phone knows of it first, then
    /// every change; `None` without an account. The server has it, and the
    /// core library asks for it each time that the app opens: until the
    /// server has answered once, a phone does not know the name of an account
    /// that has just logged in.
    pub fn own_profile(&self, sink: StreamSink<Option<OwnProfile>>) -> Result<(), UsirError> {
        let own = self.core.online.own_profile().map(|own| own.map(Into::into));
        self.core.forward(own, sink);
        Ok(())
    }

    /// Sets the account's name, at most 64 characters without the white
    /// space around it; `None` takes it away. Communities in which the user
    /// has a nickname keep that one. The app says to a key identity that
    /// everyone sees the name who knows its ID. [`Self::own_profile`] has it
    /// at once, and the server gets it as soon as it can be reached, also
    /// when the app was closed in between. Should the server refuse it, the
    /// name that others see comes back. Fails with
    /// `USIR_CLIENT_INVALID_INPUT` when it is empty or too long.
    pub async fn set_name(&self, name: Option<String>) -> Result<(), UsirError> {
        self.core.online.set_name(name.as_deref()).await
    }

    /// Sets the account's picture from the image file `path`, which the app
    /// has cut to a square; `None` takes it away. Communities in which the
    /// user has another picture keep that one. The core library scales it
    /// down and drops everything else that the file says, such as where it
    /// was taken. `path` as in [`crate::api::backup`]; the app may delete the
    /// file after this. Returns once the account's server has the picture,
    /// and fails when it does not get there; from then on it is as with a
    /// name ([`Self::set_name`]). Only when the server cannot be reached for a
    /// day right after that, the picture that others see comes back, too.
    /// Fails with `USIR_SETTINGS_PICTURE_UNSUPPORTED`, and with
    /// `USIR_MEDIA_QUOTA_EXCEEDED` when the server has no room for it.
    pub async fn set_avatar(&self, path: Option<String>) -> Result<(), UsirError> {
        settings::set_avatar(&self.core, path.as_deref()).await
    }

    /// The account's server: what this phone last heard of it first, then
    /// every change; `None` without an account, or before it has heard
    /// anything. The core library asks the server when the app comes to the
    /// foreground, at most every few minutes.
    pub fn server(&self, sink: StreamSink<Option<ServerInfo>>) -> Result<(), UsirError> {
        let says = self.core.online.server_info().map(|info| info.map(Into::into));
        self.core.forward(says, sink);
        Ok(())
    }

    /// The user has seen an announcement of the account's server
    /// (`Announcement::id`) as it was at `updated_at_ms`. When the operator
    /// changes it later, it is unread again. Does nothing when it is gone or
    /// has changed meanwhile.
    pub async fn mark_announcement_read(&self, announcement_id: String, updated_at_ms: i64) -> Result<(), UsirError> {
        let updated = Timestamp::from_millis(updated_at_ms);
        self.core.online.mark_seen(&announcement_id, updated).await
    }

    /// What takes up space on this phone. Can take seconds when there is a
    /// lot. Fails with `USIR_CLIENT_NO_SESSION` when there is no account.
    pub async fn storage_use(&self) -> Result<StorageUse, UsirError> {
        storage::in_use(&self.core).await
    }

    /// Deletes the pictures and videos (`pictures`) and the other files
    /// (`files`) of these conversations from this phone. The messages stay
    /// and say that the file was cleared. Files that the core library still
    /// has to do something with stay, such as a picture that is being sent.
    /// The app asks first and says what can be fetched again: what the server
    /// still keeps, and in a private chat that goes on also what the peer
    /// sent from phone to phone, as long as the peer keeps it. What the user
    /// sent that way is gone. The progress counts files; `stage` is `files`.
    /// Cancelled, it stops between two conversations, or between the pictures
    /// and the files of one.
    pub async fn clear_files(
        &self,
        conversation_ids: Vec<String>,
        pictures: bool,
        files: bool,
    ) -> Result<TaskHandle, UsirError> {
        Ok(storage::clear_files(&self.core, conversation_ids, pictures, files))
    }

    /// Deletes what [`StorageUse::cache_bytes`] counts.
    pub async fn clear_cache(&self) -> Result<(), UsirError> {
        self.core.online.making_room().clear_copies().await
    }
}
