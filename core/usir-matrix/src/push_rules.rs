// SPDX-License-Identifier: AGPL-3.0-only

//! The app's push rules on the account's homeserver
//! ([`usir_types::push::PushRules`]).

use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::ruma::api::client::push::{delete_pushrule, get_pushrule, set_pushrule, set_pushrule_enabled};
use matrix_sdk::ruma::push::{Action, NewConditionalPushRule, NewPushRule, NewSimplePushRule, RuleKind};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use usir_types::push::{PushRule, PushRuleKind};
use usir_types::{ErrorKind, Result, UsirError};

use crate::error::http_error;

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
