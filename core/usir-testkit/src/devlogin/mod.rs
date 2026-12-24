// SPDX-License-Identifier: AGPL-3.0-only

//! The development login of the local development server
//! (`tools/dev/env.sh up`, contract `contracts/http/dev.yaml`), for tests,
//! the command-line client and validation spikes. Never in the app: only
//! development servers (`*.usir.test`) load the module that serves it.
//!
//! Every test uses a new account with a random name, because the development
//! server keeps its data between runs:
//!
//! ```no_run
//! # async fn example() -> usir_types::Result<()> {
//! let server = usir_testkit::devlogin::DevServer::from_env();
//! let login = server.login().await?;
//! // client.login_with_token(&login.login_token, &login.device_id).await?;
//! # Ok(()) }
//! ```
//!
//! [`DevServer::get_json`] reads the client API directly, for checks of what
//! the server stores, for example that a message is only ciphertext;
//! [`DevServer::put_json`] writes to it, for what a dishonest server could
//! store, and [`DevServer::post_json`] and [`DevServer::delete_json`]
//! create and delete there, as another client of the account could.
//! [`DevClock`] is the real clock for clients under test against the
//! server, which stamps their events with its own real time.
//!
//! [`DevServer::google_login`] registers an account with the Google
//! stand-in instead, for tests of a second verification
//! ([`DevServer::google_reauth`]).
//!
//! For tests that log in as a user does, [`DevServer::mail_code`] and
//! [`DevServer::sms_code`] read the code that the server sent, and
//! [`DevServer::id_token`] is what a login service gives the app.
//! [`DevServer::pushes`] shows what reached the stand-in of the push gateway.
//! [`DevServer::dm_rule`] is for tests that play the operator of the server.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use usir_types::{Clock, DeviceId, Result, RoomId, Timestamp, UserId, UsirError};

/// The client API of the local development server.
pub const DEFAULT_HOMESERVER: &str = "http://127.0.0.1:8008";

/// Environment variable that points the tests at another development server.
pub const HOMESERVER_ENV: &str = "USIR_DEV_HOMESERVER";

/// The client API of the second local development server, `hs2.usir.test`,
/// which federates with the first one.
pub const DEFAULT_SECOND_HOMESERVER: &str = "http://127.0.0.1:8009";

/// Environment variable that points the federation tests at another second
/// server.
pub const SECOND_HOMESERVER_ENV: &str = "USIR_DEV_SECOND_HOMESERVER";

mod codes;
mod dm_rule;
mod google;
mod push;

pub use codes::{DEFAULT_MAILPIT, MAILPIT_ENV};
pub use dm_rule::DmRule;
pub use google::{DEFAULT_FAKES, FAKES_ENV, GoogleAccount};
pub use push::PUSH_GATEWAY;

const DEV_LOGIN_PATH: &str = "/_usir/client/v1/auth/dev/login";
const ATTEMPTS: u32 = 5;

/// A login token for one account, from the development login.
#[derive(Clone, PartialEq, Eq)]
pub struct DevLogin {
    /// One-time token for `m.login.token`.
    pub login_token: String,
    /// The account.
    pub user_id: UserId,
    /// The device ID to log in with. The development login accepts any,
    /// but the tests use this one, as the app does with a real login.
    pub device_id: DeviceId,
    /// The account was created by this login.
    pub new_account: bool,
}

impl std::fmt::Debug for DevLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevLogin")
            .field("login_token", &"<hidden>")
            .field("user_id", &self.user_id)
            .field("device_id", &self.device_id)
            .field("new_account", &self.new_account)
            .finish()
    }
}

/// The development server, reached over HTTP.
#[derive(Clone, Debug)]
pub struct DevServer {
    homeserver_url: String,
    /// The stand-ins of the development environment (`fakes`).
    fakes_url: String,
    /// Its mail inbox.
    mailpit_url: String,
    http: reqwest::Client,
}

impl DevServer {
    /// The server named by `USIR_DEV_HOMESERVER`, or the local one.
    pub fn from_env() -> Self {
        Self::new(std::env::var(HOMESERVER_ENV).unwrap_or_else(|_| DEFAULT_HOMESERVER.to_owned()))
    }

    /// The second server, for federation tests: the one named by
    /// `USIR_DEV_SECOND_HOMESERVER`, or the local `hs2.usir.test`.
    pub fn second_from_env() -> Self {
        Self::new(std::env::var(SECOND_HOMESERVER_ENV).unwrap_or_else(|_| DEFAULT_SECOND_HOMESERVER.to_owned()))
    }

    /// The server with the client API at `homeserver_url`.
    pub fn new(homeserver_url: impl Into<String>) -> Self {
        // reqwest uses the process-wide TLS provider; tests in one process
        // install it again and again, so the result is ignored.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let from_env = |name: &str, default: &str| {
            let url = std::env::var(name).unwrap_or_else(|_| default.to_owned());
            url.trim_end_matches('/').to_owned()
        };
        Self {
            homeserver_url: homeserver_url.into().trim_end_matches('/').to_owned(),
            fakes_url: from_env(FAKES_ENV, DEFAULT_FAKES),
            mailpit_url: from_env(MAILPIT_ENV, DEFAULT_MAILPIT),
            http: reqwest::Client::new(),
        }
    }

    /// The client API, for building clients.
    pub fn homeserver_url(&self) -> &str {
        &self.homeserver_url
    }

    /// A login token for a new account with a random name.
    pub async fn login(&self) -> Result<DevLogin> {
        self.dev_login(json!({ "v": 1 })).await
    }

    /// A login token for the account `localpart`, created if needed, with a
    /// new device ID. Tests use [`Self::login`] for their accounts, and this
    /// only for another device of one of them.
    pub async fn login_as(&self, localpart: &str) -> Result<DevLogin> {
        self.dev_login(json!({ "v": 1, "localpart": localpart })).await
    }

    /// Deletes `room` with everyone in it, as the server does with the
    /// channels of a dissolved community: no sync tells anyone. Asked with
    /// the access token of any device.
    pub async fn delete_room(&self, room: &RoomId, access_token: &str) -> Result<()> {
        let body = json!({ "v": 1, "room_id": room });
        self.post_json("/_usir/client/v1/auth/dev/delete_room", access_token, &body)
            .await?;
        Ok(())
    }

    /// `GET` of a client API path such as `/_matrix/client/v3/sync`, with
    /// the access token of a device; the JSON body of a successful response.
    pub async fn get_json(&self, path_and_query: &str, access_token: &str) -> Result<Value> {
        let url = format!("{}{path_and_query}", self.homeserver_url);
        let response = self
            .http
            .get(url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| network(path_and_query, &e))?;
        read_json(path_and_query, response).await
    }

    /// `PUT` of a client API path with a JSON body, with the access token of
    /// a device; the JSON body of a successful response.
    pub async fn put_json(&self, path_and_query: &str, access_token: &str, body: &Value) -> Result<Value> {
        let url = format!("{}{path_and_query}", self.homeserver_url);
        let response = self
            .http
            .put(url)
            .bearer_auth(access_token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| network(path_and_query, &e))?;
        read_json(path_and_query, response).await
    }

    /// `POST` of a client API path with a JSON body, with the access token of
    /// a device; the JSON body of a successful response.
    pub async fn post_json(&self, path_and_query: &str, access_token: &str, body: &Value) -> Result<Value> {
        let url = format!("{}{path_and_query}", self.homeserver_url);
        let response = self
            .http
            .post(url)
            .bearer_auth(access_token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| network(path_and_query, &e))?;
        read_json(path_and_query, response).await
    }

    /// `DELETE` of a client API path, with the access token of a device; the
    /// JSON body of a successful response.
    pub async fn delete_json(&self, path_and_query: &str, access_token: &str) -> Result<Value> {
        let url = format!("{}{path_and_query}", self.homeserver_url);
        let response = self
            .http
            .delete(url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| network(path_and_query, &e))?;
        read_json(path_and_query, response).await
    }

    async fn dev_login(&self, body: Value) -> Result<DevLogin> {
        let url = format!("{}{DEV_LOGIN_PATH}", self.homeserver_url);
        let mut wait = Duration::from_millis(250);
        let mut attempt = 1;
        loop {
            let request = self
                .http
                .post(&url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_string());
            let outcome = match request.send().await {
                Ok(response) => read_json(DEV_LOGIN_PATH, response).await,
                Err(e) => Err(network(DEV_LOGIN_PATH, &e)),
            };
            match outcome {
                Ok(json) => return parse_login(&json),
                // The server is still starting, or limits a burst of logins.
                Err(e) if e.is_retryable() && attempt < ATTEMPTS => {
                    let delay = e.retry_after_ms.map(Duration::from_millis).unwrap_or(wait);
                    pause(delay).await;
                    wait *= 2;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "waits for a real server between retries; tests of modules use the Clock"
)]
async fn pause(delay: Duration) {
    tokio::time::sleep(delay).await;
}

/// The real clock, for clients tested against a development server. The
/// server stamps events with its real time, so a client that compares its
/// own times with those of events (history invites, for one) needs the
/// real time too. Tests of modules use the `ManualClock`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DevClock;

#[async_trait]
impl Clock for DevClock {
    #[allow(
        clippy::disallowed_methods,
        reason = "clients tested against a real server compare their times with the server's"
    )]
    fn now(&self) -> Timestamp {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp::from_millis(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
    }

    async fn sleep(&self, duration: Duration) {
        pause(duration).await;
    }
}

fn parse_login(json: &Value) -> Result<DevLogin> {
    let field = |name: &str| {
        json[name]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| UsirError::internal(format!("development login: the response has no {name}")))
    };
    Ok(DevLogin {
        login_token: field("login_token")?,
        user_id: UserId::new(field("user_id")?),
        device_id: DeviceId::new(field("device_id")?),
        new_account: json["new_account"].as_bool().unwrap_or(false),
    })
}

async fn read_json(path: &str, response: reqwest::Response) -> Result<Value> {
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|e| network(path, &e))?;
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let fields = body.as_object().cloned().unwrap_or_default();
    Err(UsirError::from_answer(path, status, &fields))
}

fn network(path: &str, err: &reqwest::Error) -> UsirError {
    UsirError::network(format!(
        "{path}: request failed (timeout: {}, connect: {})",
        err.is_timeout(),
        err.is_connect()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_login_token() {
        let login = DevLogin {
            login_token: "secret-token".into(),
            user_id: UserId::new("@u:hs1.usir.test"),
            device_id: DeviceId::new("ABCDEFGHIJKLMNOP"),
            new_account: true,
        };
        assert!(!format!("{login:?}").contains("secret"));
    }

    #[test]
    fn reads_the_login_response() {
        let login = parse_login(&json!({
            "v": 1,
            "login_token": "t",
            "user_id": "@u:hs1.usir.test",
            "device_id": "ABCDEFGHIJKLMNOP",
            "new_account": true,
            "takeover_required": false,
            "expires_in_ms": 120000,
        }))
        .unwrap();
        assert_eq!(login.user_id, UserId::new("@u:hs1.usir.test"));
        assert_eq!(login.device_id, DeviceId::new("ABCDEFGHIJKLMNOP"));
        assert!(login.new_account);
        assert!(parse_login(&json!({ "v": 1 })).is_err());
    }
}
