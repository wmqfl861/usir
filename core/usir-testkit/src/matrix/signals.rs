// SPDX-License-Identifier: AGPL-3.0-only

//! What the server sends signals to a phone for: the push rules of an
//! account, and the message that is there for nothing else
//! ([`MatrixGateway::nudge`](usir_types::MatrixGateway::nudge)).

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Map, json};
use usir_types::error_codes::USIR_DM_NUDGE_LIMIT_EXCEEDED;
use usir_types::matrix::NUDGE;
use usir_types::push::{PushRule, PushRuleKind};
use usir_types::{DeviceId, MatrixGateway, PushRules, Result, RoomId, UserId, UsirError};

use super::{Account, FakeMatrix, FakeMatrixClient, Outgoing, Server, forbidden};

/// How often an account may nudge one other account in [`NUDGE_WINDOW`],
/// which begins with the first time: the default of a server
/// (`governance.nudges_per_hour`).
pub const NUDGES: usize = 3;
/// See [`NUDGES`].
pub const NUDGE_WINDOW: Duration = Duration::from_secs(60 * 60);

impl Account {
    /// Whether there was one.
    fn drop_push_rule(&mut self, kind: PushRuleKind, id: &str) -> bool {
        let before = self.push_rules.len();
        self.push_rules.retain(|(rule, _)| rule.kind != kind || rule.id != id);
        self.push_rules.len() != before
    }

    /// Those that are on.
    fn push_rules_in_use(&self) -> Vec<PushRule> {
        let on = self.push_rules.iter().filter(|(_, on)| *on);
        on.map(|(rule, _)| rule.clone()).collect()
    }
}

impl Server {
    pub(super) fn nudge(&mut self, room: &RoomId, sender: &UserId) -> Result<()> {
        self.require_joined(room, sender)?;
        // A peer who has left counts as well.
        let peer = self.room(room)?.members.keys().find(|user| *user != sender).cloned();
        let Some(peer) = peer.filter(|_| self.is_direct_chat(room)) else {
            return Err(forbidden(format!("{room} is no direct chat")));
        };
        let now = self.clock.now();
        let (since, sent) = self.nudges.entry((sender.clone(), peer)).or_insert((now, 0));
        let passed = now.saturating_duration_since(*since);
        if passed >= NUDGE_WINDOW {
            (*since, *sent) = (now, 0);
        } else if *sent == NUDGES {
            return Err(too_many_nudges(NUDGE_WINDOW - passed));
        }
        *sent += 1;
        let nudge = Outgoing {
            event_type: NUDGE,
            state_key: None,
            content: json!({ "v": 1 }),
            sent_as: None,
        };
        let devices = self.devices_in(room)?;
        self.store_event(room, sender, nudge, None, &devices)?;
        Ok(())
    }

    /// Whether the next sync of `me` tells that the push rules of the account
    /// have changed. A first one does when there are any.
    pub(super) fn has_other_push_rules(&self, me: &(UserId, DeviceId)) -> bool {
        let Some(account) = self.accounts.get(&me.0) else {
            return false;
        };
        let stand = account.devices.get(&me.1).map(|device| &device.stand);
        match stand {
            Some(stand) if stand.synced => stand.push_rule_changes != account.push_rule_changes,
            _ => !account.push_rules_in_use().is_empty(),
        }
    }

    /// A sync of `me` brings the push rules of the account as they are now.
    pub(super) fn sync_push_rules(&mut self, me: &(UserId, DeviceId)) {
        let Some(account) = self.accounts.get_mut(&me.0) else {
            return;
        };
        let (rules, changes) = (account.push_rules_in_use(), account.push_rule_changes);
        if let Some(device) = account.devices.get_mut(&me.1) {
            device.push_rules = Some(rules);
            device.stand.push_rule_changes = changes;
        }
    }

    /// Whether the server takes `room` for a direct chat: it is encrypted,
    /// of no type, and marked as one by whoever created it.
    fn is_direct_chat(&self, room: &RoomId) -> bool {
        let encrypted = self.rooms.get(room).is_some_and(|room| room.encrypted);
        let marked = || {
            let creation = self.creation_event(room)?;
            let state = &self.rooms.get(room)?.state;
            let marker = state.get(&("org.usir.dm".to_owned(), String::new()))?;
            let version = marker.content["v"].as_u64()?;
            Some(creation.content["type"].is_null() && marker.sender == creation.sender && version >= 1)
        };
        encrypted && marked() == Some(true)
    }
}

/// The answer of the server's module, `wait` before the window is over.
fn too_many_nudges(wait: Duration) -> UsirError {
    let millis = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
    let mut answer = Map::new();
    answer.insert("errcode".to_owned(), json!(USIR_DM_NUDGE_LIMIT_EXCEEDED));
    answer.insert("retry_in_ms".to_owned(), json!(millis));
    UsirError::from_answer("nudge", 403, &answer)
}

impl FakeMatrix {
    /// Test control: the push rules of the app that are on for `user`.
    pub fn push_rules_of(&self, user: &UserId) -> Vec<PushRule> {
        let server = self.lock();
        let account = server.accounts.get(user);
        account.map(Account::push_rules_in_use).unwrap_or_default()
    }

    /// Test control: how often the push rules of the app have changed for
    /// `user`. Writing one that is there already counts as well.
    pub fn push_rule_changes_of(&self, user: &UserId) -> u64 {
        let server = self.lock();
        server.accounts.get(user).map_or(0, |account| account.push_rule_changes)
    }

    /// Test control: another app of `user` switches the push rule of `kind`
    /// with the name `id` off. Whether there is one.
    pub fn switch_push_rule_off(&self, user: &UserId, kind: PushRuleKind, id: &str) -> bool {
        let mut server = self.lock();
        let Some(account) = server.accounts.get_mut(user) else {
            return false;
        };
        let mut rules = account.push_rules.iter_mut();
        let Some((_, on)) = rules.find(|(rule, _)| rule.kind == kind && rule.id == id) else {
            return false;
        };
        *on = false;
        account.push_rule_changes += 1;
        true
    }
}

#[async_trait]
impl PushRules for FakeMatrixClient {
    async fn push_rule(&self, kind: PushRuleKind, id: &str) -> Result<Option<PushRule>> {
        PushRule::check_id(kind, id)?;
        self.server.over_network(|| {
            let user = self.me(&self.server.lock())?.0;
            let mut rules = self.server.push_rules_of(&user).into_iter();
            Ok(rules.find(|rule| rule.kind == kind && rule.id == id))
        })
    }

    async fn set_push_rule(&self, rule: &PushRule) -> Result<()> {
        rule.check()?;
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            let account = server.accounts.entry(user).or_default();
            account.drop_push_rule(rule.kind, &rule.id);
            account.push_rules.push((rule.clone(), true));
            account.push_rule_changes += 1;
            Ok(())
        })
    }

    async fn remove_push_rule(&self, kind: PushRuleKind, id: &str) -> Result<()> {
        PushRule::check_id(kind, id)?;
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            let account = server.accounts.entry(user).or_default();
            account.push_rule_changes += u64::from(account.drop_push_rule(kind, id));
            Ok(())
        })
    }

    async fn synced_push_rules(&self) -> Result<Option<Vec<PushRule>>> {
        // The phone knows, whether or not the login still counts.
        let session = self.session().ok_or_else(UsirError::no_session)?;
        let server = self.server.lock();
        let account = server.accounts.get(&session.user_id);
        let device = account.and_then(|account| account.devices.get(&session.device_id));
        Ok(device.and_then(|device| device.push_rules.clone()))
    }
}
