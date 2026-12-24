// SPDX-License-Identifier: AGPL-3.0-only

//! The rule of the server that a direct chat has two members, for the tests
//! that play its operator.

use std::fs::File;
use std::panic::{AssertUnwindSafe, resume_unwind};

use futures::FutureExt;
use serde_json::json;

use super::DevServer;

/// The switch of the rules for direct chats (`contracts/http/dev.yaml`).
const DM_RULES: &str = "/_usir/client/v1/auth/dev/dm_rules";

/// A turn with the rule that a direct chat has two members.
///
/// The rule holds for all chats on the server. So one test at a time has the
/// turn, whichever program of this machine it belongs to, and whoever needs
/// the rule to be on waits for its turn as well.
pub struct DmRule<'a> {
    server: &'a DevServer,
    access_token: &'a str,
    /// Locked, until this is dropped or the program ends.
    _turn: File,
}

impl DevServer {
    /// Waits for the turn with the rule for direct chats, and holds up the
    /// thread for so long. `access_token` is that of any device.
    pub fn dm_rule<'a>(&'a self, access_token: &'a str) -> DmRule<'a> {
        let turn = File::create(std::env::temp_dir().join("usir-dev-dm-rule.lock")).unwrap();
        turn.lock().unwrap();
        DmRule {
            server: self,
            access_token,
            _turn: turn,
        }
    }
}

impl DmRule<'_> {
    /// Whether the server keeps direct chats to two accounts.
    pub async fn is_on(&self) -> bool {
        let rules = self.server.get_json(DM_RULES, self.access_token).await.unwrap();
        rules["two_person"].as_bool().unwrap()
    }

    /// Does `operated` without the rule, which is on again afterwards, also
    /// when that panics.
    pub async fn off<T>(&self, operated: impl Future<Output = T>) -> T {
        self.turn(false).await;
        let result = AssertUnwindSafe(operated).catch_unwind().await;
        self.turn(true).await;
        result.unwrap_or_else(|panic| resume_unwind(panic))
    }

    async fn turn(&self, on: bool) {
        let rules = json!({ "v": 1, "two_person": on });
        let rules = self.server.put_json(DM_RULES, self.access_token, &rules).await.unwrap();
        assert_eq!(rules["two_person"], on, "the switch took");
    }
}
