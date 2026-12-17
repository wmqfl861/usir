// SPDX-License-Identifier: AGPL-3.0-only

//! [`SettingsApi`]: Profile, language, notification settings, privacy settings, the default delivery settings of private chats, and storage usage and cleanup.
//!
//! Defined and implemented by WP3, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct SettingsApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl SettingsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
