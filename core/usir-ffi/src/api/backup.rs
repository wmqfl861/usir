// SPDX-License-Identifier: AGPL-3.0-only

//! [`BackupApi`]: Exporting and importing backup files, opening one as a read-only archive, face-to-face migration, restoring from the server, and exporting contacts and communities.
//!
//! Defined and implemented by WP4, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct BackupApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl BackupApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
