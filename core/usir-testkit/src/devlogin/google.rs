// SPDX-License-Identifier: AGPL-3.0-only

//! Accounts of the Google stand-in of the development environment, for
//! tests that need a second verification (C3 `reauth/start` and
//! `reauth/verify`): an account of the development login has no login
//! method to verify with.
//!
//! The stand-in (`fakes`, `server/deploy/dev/fakes/fakes.py`) signs an ID
//! token for any `sub`, audience and nonce, and its helper solves the proof
//! of work that a registration needs. The nonces are made as C7
//! `contracts/formats/oidc-nonce.md` says. The server limits Google logins
//! and second verifications per client address, and every request from the
//! host counts under one address, so a refusal with a wait is retried after
//! that wait.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use usir_types::server_api::LoginService;
use usir_types::{Result, UserId, UsirError};

use super::{DevLogin, DevServer, parse_login, pause, read_json};

/// The stand-ins of the development environment, on the host.
pub const DEFAULT_FAKES: &str = "http://127.0.0.1:8090";

/// Environment variable that points the tests at other stand-ins.
pub const FAKES_ENV: &str = "USIR_DEV_FAKES";

/// The client IDs of the system's sign-in with the stand-ins
/// (`server/deploy/dev/synapse/common.yaml`).
const GOOGLE_CLIENT_ID: &str = "dev-android.apps.googleusercontent.com";
const APPLE_CLIENT_ID: &str = "org.usir.dev";
const LOGIN_NONCE_LABEL: &[u8] = b"usir:oidc-nonce:v1";
const REAUTH_NONCE_LABEL: &[u8] = b"usir:oidc-reauth:v1";
const AUTH: &str = "/_usir/client/v1/auth";
const ATTEMPTS: u32 = 8;

/// An account registered with the Google stand-in.
#[derive(Clone)]
pub struct GoogleAccount {
    /// The stand-in's `sub` of the account, random.
    sub: String,
    /// The account.
    pub user_id: UserId,
}

impl std::fmt::Debug for GoogleAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleAccount")
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

/// The nonce for the identity provider (C7 `oidc-nonce.md`):
/// base64url(SHA-256(`label` ‖ `id` decoded ‖ `server_name`)).
fn nonce(label: &[u8], id: &str, server_name: &str) -> Result<String> {
    let id = URL_SAFE_NO_PAD
        .decode(id)
        .map_err(|_| UsirError::internal("the server sent an ID that is not base64url"))?;
    let digest = Sha256::new()
        .chain_update(label)
        .chain_update(&id)
        .chain_update(server_name.as_bytes())
        .finalize();
    Ok(URL_SAFE_NO_PAD.encode(digest))
}

fn field(json: &Value, name: &str) -> Result<String> {
    json[name]
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| UsirError::internal(format!("the response has no {name}")))
}

impl DevServer {
    /// A new account registered with the Google stand-in under a random
    /// `sub`, and a login token for its first device. The account passes
    /// second verifications ([`Self::google_reauth`]); its other devices
    /// log in with [`Self::login_as`] like any account.
    pub async fn google_login(&self) -> Result<(GoogleAccount, DevLogin)> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| UsirError::internal("no random bytes"))?;
        let sub = format!("usir-test-{}", URL_SAFE_NO_PAD.encode(random));
        let server_name = self.server_name().await?;
        let started = self
            .post_auth("/oidc/nonce", &json!({ "v": 1, "provider": "google" }))
            .await?;
        let server_nonce = field(&started, "server_nonce")?;
        let id_token = self
            .id_token(
                LoginService::Google,
                &sub,
                &nonce(LOGIN_NONCE_LABEL, &server_nonce, &server_name)?,
            )
            .await?;
        let puzzle = self
            .post_auth("/challenge", &json!({ "v": 1, "method": "google" }))
            .await?;
        let solved = self.post_fakes("/_fake/pow", &puzzle["params"]).await?;
        let body = json!({
            "v": 1,
            "id_token": id_token,
            "server_nonce": server_nonce,
            "challenge": { "challenge_id": puzzle["challenge_id"], "solution": solved["solution"] },
        });
        let login = parse_login(&self.post_auth("/oidc/google", &body).await?)?;
        if !login.new_account {
            return Err(UsirError::internal(
                "the Google stand-in logged in to an earlier account",
            ));
        }
        let account = GoogleAccount {
            sub,
            user_id: login.user_id.clone(),
        };
        Ok((account, login))
    }

    /// The credential of a second verification of `account` by Google, for
    /// the Matrix UIA session `uia_session` (purpose `matrix_uia`).
    pub async fn google_reauth(&self, account: &GoogleAccount, uia_session: &str) -> Result<String> {
        let server_name = self.server_name().await?;
        let body = json!({
            "v": 1,
            "purpose": "matrix_uia",
            "method": "google",
            "user_id": account.user_id.as_str(),
            "uia_session": uia_session,
        });
        let started = self.post_auth("/reauth/start", &body).await?;
        let reauth_id = field(&started, "reauth_id")?;
        let id_token = self
            .id_token(
                LoginService::Google,
                &account.sub,
                &nonce(REAUTH_NONCE_LABEL, &reauth_id, &server_name)?,
            )
            .await?;
        let body = json!({ "v": 1, "reauth_id": reauth_id, "id_token": id_token });
        let verified = self.post_auth("/reauth/verify", &body).await?;
        if verified["user_id"].as_str() != Some(account.user_id.as_str()) {
            return Err(UsirError::internal("the credential is for another account"));
        }
        field(&verified, "credential")
    }

    /// The server's name, from `server_info`.
    pub async fn server_name(&self) -> Result<String> {
        let path = "/_usir/client/v1/server_info";
        let url = format!("{}{path}", self.homeserver_url);
        let response = self.http.get(url).send().await.map_err(|e| super::network(path, &e))?;
        field(&read_json(path, response).await?, "server_name")
    }

    /// What the stand-in of `service` gives the app when `sub` signs in there
    /// for `nonce`: an identity token. Everybody has an account.
    pub async fn id_token(&self, service: LoginService, sub: &str, nonce: &str) -> Result<String> {
        let (path, client_id) = match service {
            LoginService::Google => ("/_fake/oidc/google/id_token", GOOGLE_CLIENT_ID),
            LoginService::Apple => ("/_fake/oidc/apple/id_token", APPLE_CLIENT_ID),
        };
        let body = json!({ "sub": sub, "aud": client_id, "nonce": nonce });
        field(&self.post_fakes(path, &body).await?, "id_token")
    }

    async fn post_fakes(&self, path: &str, body: &Value) -> Result<Value> {
        let url = format!("{}{path}", self.fakes_url);
        self.post_with_retries(&url, path, body).await
    }

    async fn post_auth(&self, path: &str, body: &Value) -> Result<Value> {
        let path = format!("{AUTH}{path}");
        let url = format!("{}{path}", self.homeserver_url);
        self.post_with_retries(&url, &path, body).await
    }

    /// Posts `body`, again after the wait a refusal names (the limits per
    /// client address) or a growing one when the server is busy.
    async fn post_with_retries(&self, url: &str, path: &str, body: &Value) -> Result<Value> {
        let mut wait = Duration::from_millis(500);
        let mut attempt = 1;
        loop {
            let request = self
                .http
                .post(url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_string());
            let outcome = match request.send().await {
                Ok(response) => read_json(path, response).await,
                Err(e) => Err(super::network(path, &e)),
            };
            match outcome {
                Err(e) if e.is_retryable() && attempt < ATTEMPTS => {
                    let delay = e.retry_after_ms.map(Duration::from_millis).unwrap_or(wait);
                    pause(delay).await;
                    wait *= 2;
                    attempt += 1;
                }
                outcome => return outcome,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of C7 `contracts/testvectors/oidc-nonce/`.
    fn cases(file: &str) -> Vec<Value> {
        let path = format!(
            "{}/../../contracts/testvectors/oidc-nonce/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).expect("the C7 vectors");
        let vectors: Value = serde_json::from_str(&text).expect("JSON");
        vectors["cases"].as_array().expect("cases").clone()
    }

    #[test]
    fn nonces_are_those_of_c7() {
        let logins = cases("nonce.json");
        assert!(!logins.is_empty());
        for case in logins {
            let got = nonce(
                LOGIN_NONCE_LABEL,
                case["server_nonce"].as_str().unwrap(),
                case["server_name"].as_str().unwrap(),
            )
            .unwrap();
            assert_eq!(got, case["nonce"].as_str().unwrap(), "{}", case["id"]);
        }
        let reauths = cases("reauth.json");
        assert!(!reauths.is_empty());
        for case in reauths {
            let reauth_id = case["reauth_id"].as_str().unwrap();
            let server_name = case["server_name"].as_str().unwrap();
            let got = nonce(REAUTH_NONCE_LABEL, reauth_id, server_name).unwrap();
            assert_eq!(got, case["nonce"].as_str().unwrap(), "{}", case["id"]);
            let login = nonce(LOGIN_NONCE_LABEL, reauth_id, server_name).unwrap();
            assert_eq!(login, case["login_nonce"].as_str().unwrap(), "{}", case["id"]);
        }
    }
}
