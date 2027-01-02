// SPDX-License-Identifier: AGPL-3.0-only

//! The ignore list of an account, and what the server keeps away from the
//! account for it
//! ([`MatrixGateway::set_ignore_list`](usir_types::MatrixGateway::set_ignore_list)).

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use usir_types::matrix::SyncItem;
use usir_types::{DeviceId, MatrixGateway, Result, UserId, UsirError};

use super::{FakeMatrixClient, Server};

/// The account data that the list is in.
const IGNORE_LIST: &str = "m.ignored_user_list";

impl Server {
    /// Whom `user` ignores; `None` when the account never said so.
    fn ignore_list(&self, user: &UserId) -> Option<BTreeSet<UserId>> {
        let content = self.global_account_data(user, IGNORE_LIST)?;
        let users = content["ignored_users"].as_object().into_iter().flatten();
        Some(users.map(|(user, _)| UserId::new(user.as_str())).collect())
    }

    fn ignores(&self, user: &UserId, other: &UserId) -> bool {
        let content = self.global_account_data(user, IGNORE_LIST);
        content.is_some_and(|content| content["ignored_users"].get(other.as_str()).is_some())
    }

    /// Whether the server keeps an event of `sender` away from `user`. As
    /// Synapse, it gives state events to everybody in the room.
    pub(super) fn keeps_away(&self, user: &UserId, sender: &UserId, state_key: Option<&str>) -> bool {
        state_key.is_none() && self.ignores(user, sender)
    }

    /// The same for `item`, which a sync of `user` would bring.
    pub(super) fn keeps_out_of_sync(&self, user: &UserId, item: &SyncItem) -> bool {
        match item {
            SyncItem::Timeline(event) => self.keeps_away(user, &event.sender, event.state_key.as_deref()),
            SyncItem::Invited { inviter, .. } => inviter.as_ref().is_some_and(|inviter| self.ignores(user, inviter)),
            _ => false,
        }
    }

    /// A sync of `me` brings the list as it is now.
    pub(super) fn sync_ignore_list(&mut self, me: &(UserId, DeviceId)) {
        let list = self.ignore_list(&me.0);
        if let Some(device) = self.device_mut(me) {
            device.ignore_list = list;
        }
    }
}

impl FakeMatrixClient {
    pub(super) fn synced_ignore_list(&self) -> Result<Option<BTreeSet<UserId>>> {
        // The phone knows, whether or not the login still counts.
        let session = self.session().ok_or_else(UsirError::no_session)?;
        let server = self.server.lock();
        let account = server.accounts.get(&session.user_id);
        let device = account.and_then(|account| account.devices.get(&session.device_id));
        Ok(device.and_then(|device| device.ignore_list.clone()))
    }

    pub(super) fn write_ignore_list(&self, users: &BTreeSet<UserId>) -> Result<()> {
        let users: Map<String, Value> = users.iter().map(|user| (user.to_string(), json!({}))).collect();
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            server.put(&user, IGNORE_LIST, json!({ "ignored_users": users }))
        })
    }
}
