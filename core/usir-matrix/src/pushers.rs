// SPDX-License-Identifier: AGPL-3.0-only

//! The account's registrations for push on its homeserver
//! ([`usir_types::push`]).

use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::push::{
    Pusher as SdkPusher, PusherIds, PusherInit, PusherKind, get_pushers, set_pusher,
};
use serde_json::Value;
use usir_types::push::Pusher;
use usir_types::{Result, UsirError};

use crate::error::http_error;

/// Every registration with a push gateway. Those by email are none.
pub(crate) async fn list(client: &Client) -> Result<Vec<Pusher>> {
    let answer = client.send(get_pushers::v3::Request::new()).await;
    let answer = answer.map_err(|e| http_error("ask for the registrations for push", &e))?;
    Ok(answer.pushers.into_iter().filter_map(from_sdk).collect())
}

/// Sets `pusher`, also when the same phone was registered by another account
/// of this server, which then loses it (`append` is false).
pub(crate) async fn set(client: &Client, pusher: &Pusher) -> Result<()> {
    let data = serde_json::from_value(Value::Object(pusher.data.clone()));
    let data = data.map_err(|_| UsirError::invalid_input("the registration for push names no push gateway"))?;
    let pusher = PusherInit {
        ids: PusherIds::new(pusher.pushkey.clone(), pusher.app_id.clone()),
        kind: PusherKind::Http(data),
        app_display_name: pusher.app_display_name.clone(),
        device_display_name: pusher.device_display_name.clone(),
        profile_tag: pusher.profile_tag.clone(),
        lang: pusher.lang.clone(),
    };
    let request = set_pusher::v3::Request::post(pusher.into());
    let answer = client.send(request).await;
    answer.map(drop).map_err(|e| http_error("register for push", &e))
}

pub(crate) async fn remove(client: &Client, app_id: &str, pushkey: &str) -> Result<()> {
    let ids = PusherIds::new(pushkey.to_owned(), app_id.to_owned());
    let answer = client.send(set_pusher::v3::Request::delete(ids)).await;
    answer
        .map(drop)
        .map_err(|e| http_error("end a registration for push", &e))
}

fn from_sdk(pusher: SdkPusher) -> Option<Pusher> {
    let PusherKind::Http(data) = pusher.kind else {
        return None;
    };
    let Ok(Value::Object(data)) = serde_json::to_value(data) else {
        return None;
    };
    Some(Pusher {
        app_id: pusher.ids.app_id,
        pushkey: pusher.ids.pushkey,
        app_display_name: pusher.app_display_name,
        device_display_name: pusher.device_display_name,
        profile_tag: pusher.profile_tag,
        lang: pusher.lang,
        data,
    })
}
