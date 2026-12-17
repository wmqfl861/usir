// SPDX-License-Identifier: AGPL-3.0-only

//! [`DiagnosticsApi`]: Measurements for tests and diagnostics: direct connection timings, push arrival times, archive performance. Never any message content.
//!
//! Defined and implemented by WP3（各项数据由产生它的工作包提供）, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct DiagnosticsApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl DiagnosticsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}
