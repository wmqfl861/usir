// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and the settings of `usir-core`.

use std::path::Path;

use usir_core::{Language, online};
use usir_types::UsirError;

use crate::api::settings::{AppLanguage, NotificationContent, OwnProfile, Settings};
use crate::core::Core;
use crate::pictures;

/// The file is no picture, or of a kind that the core library does not read.
const PICTURE_UNSUPPORTED: &str = "USIR_SETTINGS_PICTURE_UNSUPPORTED";

/// Gives the account the picture in the file at `path`, or takes it away.
pub(crate) async fn set_avatar(core: &Core, path: Option<&str>) -> Result<(), UsirError> {
    let set = core.online.set_avatar(path.map(Path::new)).await;
    set.map_err(pictures::unsupported(PICTURE_UNSUPPORTED))
}

impl From<online::Settings> for Settings {
    fn from(online::Settings { account, phone }: online::Settings) -> Self {
        Self {
            never_server: account.never_server,
            hide_ip: account.hide_ip,
            accept_nudges: account.accept_nudges,
            requests_from_communities: account.requests_from_communities,
            notification_content: account.notification_content.into(),
            language: phone.language.map(Into::into),
            app_lock: phone.app_lock,
        }
    }
}

impl From<online::OwnProfile> for OwnProfile {
    fn from(online::OwnProfile { user_id, name, avatar }: online::OwnProfile) -> Self {
        Self {
            user_id: user_id.as_str().to_owned(),
            name,
            avatar,
        }
    }
}

impl From<online::NotificationContent> for NotificationContent {
    fn from(content: online::NotificationContent) -> Self {
        match content {
            online::NotificationContent::NameOnly => Self::NameOnly,
            online::NotificationContent::SenderAndText => Self::SenderAndText,
        }
    }
}

impl From<NotificationContent> for online::NotificationContent {
    fn from(content: NotificationContent) -> Self {
        match content {
            NotificationContent::NameOnly => Self::NameOnly,
            NotificationContent::SenderAndText => Self::SenderAndText,
        }
    }
}

impl From<Language> for AppLanguage {
    fn from(language: Language) -> Self {
        match language {
            Language::ChineseSimplified => Self::ChineseSimplified,
            Language::English => Self::English,
        }
    }
}

impl From<AppLanguage> for Language {
    fn from(language: AppLanguage) -> Self {
        match language {
            AppLanguage::ChineseSimplified => Self::ChineseSimplified,
            AppLanguage::English => Self::English,
        }
    }
}
