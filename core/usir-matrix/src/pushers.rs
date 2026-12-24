// SPDX-License-Identifier: AGPL-3.0-only

//! The account's registrations for push on its homeserver
//! ([`usir_types::push`]), by way of the SDK's client while the app runs, and
//! by [`MatrixPushers`] while it does not.

use std::time::Duration;

use async_trait::async_trait;
use matrix_sdk::Client;
use matrix_sdk::reqwest::header::CONTENT_TYPE;
use matrix_sdk::reqwest::{self, RequestBuilder};
use matrix_sdk::ruma::api::client::push::{
    Pusher as SdkPusher, PusherIds, PusherInit, PusherKind, get_pushers, set_pusher,
};
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::Value;
use usir_types::matrix::Session;
use usir_types::push::Pusher;
use usir_types::{Pushers, Result, UsirError};

use crate::error::http_error;
use crate::request::{address, answer, client};

/// Every registration with a push gateway. Those by email are none.
pub(crate) async fn list(client: &Client) -> Result<Vec<Pusher>> {
    let answer = client.send(get_pushers::v3::Request::new()).await;
    let answer = answer.map_err(|e| http_error("ask for the registrations for push", &e))?;
    Ok(answer.pushers.into_iter().filter_map(from_sdk).collect())
}

/// Sets `pusher`, also when the same phone was registered by another account
/// of this server, which then loses it (`append` is false).
pub(crate) async fn set(client: &Client, pusher: &Pusher) -> Result<()> {
    let request = set_pusher::v3::Request::post(to_sdk(pusher)?);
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

/// The registrations of an account without the SDK's client, for when the app
/// is not running: that one needs the stores of the SDK, which only one
/// process may have open.
pub struct MatrixPushers {
    http: reqwest::Client,
    homeserver_url: String,
    access_token: String,
}

/// How long an answer to [`MatrixPushers`] may take.
const WITHIN: Duration = Duration::from_secs(20);

/// The most bytes of one: a server lets an account have any number of
/// registrations, and each is about a kilobyte.
const MOST: usize = 1024 * 1024;

impl MatrixPushers {
    /// For the account of `session` on the homeserver at `homeserver_url`.
    /// Makes no request.
    pub fn new(homeserver_url: &str, session: &Session) -> Result<Self> {
        Ok(Self {
            http: client(WITHIN)?,
            homeserver_url: homeserver_url.to_owned(),
            access_token: session.access_token.clone(),
        })
    }

    async fn ask<T: DeserializeOwned>(&self, step: &str, request: RequestBuilder) -> Result<T> {
        answer(step, request.bearer_auth(&self.access_token), MOST).await
    }

    async fn set(&self, step: &str, request: &set_pusher::v3::Request) -> Result<()> {
        let body = serde_json::to_string(&request.action);
        let body = body.map_err(|_| UsirError::internal(format!("{step}: not written")))?;
        let url = address(&self.homeserver_url, ["client", "v3"], &["pushers", "set"], &[])?;
        let request = self.http.post(url).header(CONTENT_TYPE, "application/json").body(body);
        self.ask::<IgnoredAny>(step, request).await.map(drop)
    }
}

#[async_trait]
impl Pushers for MatrixPushers {
    async fn pushers(&self) -> Result<Vec<Pusher>> {
        #[derive(Deserialize)]
        struct Registrations {
            pushers: Vec<SdkPusher>,
        }
        let url = address(&self.homeserver_url, ["client", "v3"], &["pushers"], &[])?;
        let step = "ask for the registrations for push";
        let answer: Registrations = self.ask(step, self.http.get(url)).await?;
        Ok(answer.pushers.into_iter().filter_map(from_sdk).collect())
    }

    async fn set_pusher(&self, pusher: &Pusher) -> Result<()> {
        let request = set_pusher::v3::Request::post(to_sdk(pusher)?);
        self.set("register for push", &request).await
    }

    async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()> {
        let ids = PusherIds::new(pushkey.to_owned(), app_id.to_owned());
        let request = set_pusher::v3::Request::delete(ids);
        self.set("end a registration for push", &request).await
    }
}

fn to_sdk(pusher: &Pusher) -> Result<SdkPusher> {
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
    Ok(pusher.into())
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
