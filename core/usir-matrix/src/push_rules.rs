// SPDX-License-Identifier: AGPL-3.0-only

//! The app's push rules on the account's homeserver
//! ([`usir_types::push::PushRules`]).

use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::ruma::api::client::push::{delete_pushrule, get_pushrule, set_pushrule, set_pushrule_enabled};
use matrix_sdk::ruma::events::GlobalAccountDataEventType;
use matrix_sdk::ruma::push::{Action, NewConditionalPushRule, NewPushRule, NewSimplePushRule, RuleKind};
use matrix_sdk::sync::SyncResponse;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use usir_types::push::{PushRule, PushRuleKind};
use usir_types::{ErrorKind, Result, UsirError};

use crate::error::{http_error, sdk};

pub(crate) async fn get(client: &Client, kind: PushRuleKind, id: &str) -> Result<Option<PushRule>> {
    PushRule::check_id(kind, id)?;
    let request = get_pushrule::v3::Request::new(to_sdk(kind), id.to_owned());
    let answer = client
        .send(request)
        .await
        .map_err(|e| http_error("read a push rule", &e));
    let Some(answer) = if_found(answer)? else {
        return Ok(None);
    };
    let rule = answer.rule;
    Ok(rule.enabled.then(|| PushRule {
        kind,
        id: rule.rule_id,
        conditions: written(rule.conditions.unwrap_or_default()),
        actions: written(rule.actions),
    }))
}

pub(crate) async fn set(client: &Client, rule: &PushRule) -> Result<()> {
    rule.check()?;
    let actions = read(&rule.actions)?;
    let new = match rule.kind {
        PushRuleKind::Override => NewPushRule::Override(conditional(rule, actions)?),
        PushRuleKind::Underride => NewPushRule::Underride(conditional(rule, actions)?),
        PushRuleKind::Room => {
            let room = OwnedRoomId::try_from(rule.id.as_str());
            let room = room.map_err(|_| UsirError::invalid_input("not the ID of a room"))?;
            NewPushRule::Room(NewSimplePushRule::new(room, actions))
        }
    };
    let answer = client.send(set_pushrule::v3::Request::new(new)).await;
    answer.map_err(|e| http_error("write a push rule", &e))?;
    // One that was switched off stays so when it is written again.
    let on = set_pushrule_enabled::v3::Request::enable(to_sdk(rule.kind), rule.id.clone());
    let answer = client.send(on).await;
    answer.map(drop).map_err(|e| http_error("switch a push rule on", &e))
}

pub(crate) async fn remove(client: &Client, kind: PushRuleKind, id: &str) -> Result<()> {
    PushRule::check_id(kind, id)?;
    let request = delete_pushrule::v3::Request::new(to_sdk(kind), id.to_owned());
    let answer = client
        .send(request)
        .await
        .map_err(|e| http_error("remove a push rule", &e));
    if_found(answer).map(drop)
}

/// Whether `response` has the push rules of the account, which the server
/// sends when they are others than before. The first sync of a device has them
/// in any case: there it takes one of the app's.
pub(crate) fn come_with(response: &SyncResponse, is_first: bool) -> bool {
    let is_about_them = |event_type: &str| event_type == GlobalAccountDataEventType::PushRules.to_string();
    response.account_data.iter().any(|event| {
        let event_type: Option<String> = event.get_field("type").ok().flatten();
        let content = || event.get_field::<Value>("content").ok().flatten();
        let has_ours = || content().is_some_and(|content| !of_the_app(&content).is_empty());
        event_type.is_some_and(|event_type| is_about_them(&event_type)) && (!is_first || has_ours())
    })
}

/// Those of the app that are on, as the SDK has them from the last sync.
pub(crate) async fn synced(client: &Client) -> Result<Option<Vec<PushRule>>> {
    let account = client.account();
    let kept = account.account_data_raw(GlobalAccountDataEventType::PushRules).await;
    let Some(kept) = kept.map_err(|e| sdk("read the push rules", e))? else {
        return Ok(None);
    };
    let content: serde_json::Result<Value> = kept.deserialize_as_unchecked();
    let content = content.map_err(|_| UsirError::internal("the push rules are not JSON"))?;
    Ok(Some(of_the_app(&content)))
}

/// The rules of the app that are on, among all of an account
/// (`m.push_rules`). The others are the server's own, and anybody's: what
/// this app cannot read there does not matter.
fn of_the_app(all: &Value) -> Vec<PushRule> {
    let kinds = [
        ("override", PushRuleKind::Override),
        ("room", PushRuleKind::Room),
        ("underride", PushRuleKind::Underride),
    ];
    let parts = |part: &Value| part.as_array().cloned().unwrap_or_default();
    let mut found = Vec::new();
    for (name, kind) in kinds {
        for rule in parts(&all["global"][name]) {
            let rule_id = rule["rule_id"].as_str().unwrap_or_default();
            if rule["enabled"] == true && PushRule::check_id(kind, rule_id).is_ok() {
                found.push(PushRule {
                    kind,
                    id: rule_id.to_owned(),
                    conditions: parts(&rule["conditions"]),
                    actions: parts(&rule["actions"]),
                });
            }
        }
    }
    found
}

fn conditional(rule: &PushRule, actions: Vec<Action>) -> Result<NewConditionalPushRule> {
    let conditions = read(&rule.conditions)?;
    Ok(NewConditionalPushRule::new(rule.id.clone(), conditions, actions))
}

/// `None` when the server knows no such rule.
fn if_found<T>(answer: Result<T>) -> Result<Option<T>> {
    match answer {
        Err(e) if e.kind == ErrorKind::NotFound => Ok(None),
        answer => answer.map(Some),
    }
}

fn to_sdk(kind: PushRuleKind) -> RuleKind {
    match kind {
        PushRuleKind::Override => RuleKind::Override,
        PushRuleKind::Room => RuleKind::Room,
        PushRuleKind::Underride => RuleKind::Underride,
    }
}

/// The SDK's types for the conditions or actions of a rule.
fn read<T: DeserializeOwned>(parts: &[Value]) -> Result<Vec<T>> {
    let parts: serde_json::Result<_> = parts.iter().cloned().map(serde_json::from_value).collect();
    parts.map_err(|_| UsirError::invalid_input("not a push rule of Matrix"))
}

fn written<T: Serialize>(parts: Vec<T>) -> Vec<Value> {
    let parts = parts
        .into_iter()
        .map(|part| serde_json::to_value(part).unwrap_or(Value::Null));
    parts.collect()
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::serde::Raw;
    use serde_json::json;

    use super::*;

    fn response(account_data: &[Value]) -> SyncResponse {
        let raw = |event: &Value| Raw::new(event).expect("JSON").cast_unchecked();
        SyncResponse {
            account_data: account_data.iter().map(raw).collect(),
            ..SyncResponse::default()
        }
    }

    /// As Synapse writes them.
    #[test]
    fn the_rules_of_the_app_are_found_among_all_of_the_account() {
        let quiet = json!({ "rule_id": "!quiet:hs1.usir.test", "actions": [], "enabled": true, "default": false });
        let condition = json!({ "kind": "event_match", "key": "type", "pattern": "org.usir.test" });
        let loud = json!({
            "rule_id": "org.usir.test",
            "conditions": [condition],
            "actions": ["notify", { "set_tweak": "sound", "value": "default" }],
            "enabled": true,
            "default": false,
        });
        let off = json!({ "rule_id": "org.usir.off", "conditions": [], "actions": [], "enabled": false });
        let servers = json!({
            "rule_id": ".m.rule.message",
            "conditions": [{ "kind": "org.example.unheard_of" }],
            "actions": ["notify"],
            "enabled": true,
            "default": true,
        });
        let content = json!({
            "global": {
                "override": [off],
                "content": [{ "rule_id": ".m.rule.contains_user_name", "pattern": "alice", "enabled": true }],
                "room": [quiet],
                "sender": [],
                "underride": [loud, servers, { "rule_id": 1, "enabled": true }],
            },
            "device": {},
        });
        let ours = [
            PushRule {
                kind: PushRuleKind::Room,
                id: "!quiet:hs1.usir.test".to_owned(),
                conditions: Vec::new(),
                actions: Vec::new(),
            },
            PushRule {
                kind: PushRuleKind::Underride,
                id: "org.usir.test".to_owned(),
                conditions: vec![condition],
                actions: vec![json!("notify"), json!({ "set_tweak": "sound", "value": "default" })],
            },
        ];
        assert_eq!(of_the_app(&content), ours);
        assert_eq!(of_the_app(&json!({})), []);

        let other = json!({ "type": "m.direct", "content": {} });
        let rules = |content: &Value| json!({ "type": "m.push_rules", "content": content });
        for is_first in [true, false] {
            assert!(!come_with(&response(&[]), is_first));
            assert!(!come_with(&response(std::slice::from_ref(&other)), is_first));
            assert!(come_with(&response(&[other.clone(), rules(&content)]), is_first));
        }
        // They are gone, or a new account has none yet.
        let none = response(&[rules(&json!({ "global": { "underride": [servers] } }))]);
        assert!(come_with(&none, false) && !come_with(&none, true));
    }
}
