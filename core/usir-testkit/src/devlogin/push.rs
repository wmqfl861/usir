// SPDX-License-Identifier: AGPL-3.0-only

//! What reaches the push gateway, which is a stand-in (`fakes`) here.

use serde_json::Value;
use usir_types::Result;

use super::DevServer;
use super::codes::query_value;

/// The stand-in as the homeservers reach it: the `url` of a registration
/// whose signals [`DevServer::pushes`] shows.
pub const PUSH_GATEWAY: &str = "http://fakes:8090/_matrix/push/v1/notify";

impl DevServer {
    /// The signals that the gateway has got for the phone with `pushkey`, the
    /// oldest first: each `notification` as the homeserver sent it.
    pub async fn pushes(&self, pushkey: &str) -> Result<Vec<Value>> {
        let url = format!("{}/_fake/push?pushkey={}", self.fakes_url, query_value(pushkey));
        let listed = self.get_outside(&url).await?;
        let kept = listed["notifications"].as_array().into_iter().flatten();
        Ok(kept.map(|entry| entry["notification"].clone()).collect())
    }
}
