// SPDX-License-Identifier: AGPL-3.0-only

//! Whom the account's homeserver keeps away from it: its ignore list
//! (`m.ignored_user_list`).

use std::collections::BTreeSet;

use matrix_sdk::Client;
use matrix_sdk::ruma::events::GlobalAccountDataEventType;
use matrix_sdk::ruma::serde::Raw;
use serde_json::{Map, Value, json};
use usir_types::{Result, UserId, UsirError};

use crate::error::sdk;

/// The list as the SDK has it from the last sync.
pub(crate) async fn synced(client: &Client) -> Result<Option<BTreeSet<UserId>>> {
    let account = client.account();
    let kept = account
        .account_data_raw(GlobalAccountDataEventType::IgnoredUserList)
        .await;
    let Some(kept) = kept.map_err(|e| sdk("read the ignore list", e))? else {
        return Ok(None);
    };
    let content: serde_json::Result<Value> = kept.deserialize_as_unchecked();
    let content = content.map_err(|_| UsirError::internal("the ignore list is not JSON"))?;
    // The server takes whatever another app writes there.
    let users = content["ignored_users"].as_object().into_iter().flatten();
    Ok(Some(users.map(|(user, _)| UserId::new(user.as_str())).collect()))
}

pub(crate) async fn write(client: &Client, users: &BTreeSet<UserId>) -> Result<()> {
    let users: Map<String, Value> = users.iter().map(|user| (user.to_string(), json!({}))).collect();
    let content = Raw::new(&json!({ "ignored_users": users }))
        .map_err(|e| UsirError::internal(format!("write the ignore list: {e}")))?
        .cast_unchecked();
    let account = client.account();
    let written = account
        .set_account_data_raw(GlobalAccountDataEventType::IgnoredUserList, content)
        .await;
    written.map(drop).map_err(|e| sdk("write the ignore list", e))
}
