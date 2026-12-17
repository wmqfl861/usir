// SPDX-License-Identifier: AGPL-3.0-only

//! [`DirectoryApi`]: Interest categories, and search by category, tag and keyword.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct DirectoryApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl DirectoryApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
