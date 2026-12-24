// SPDX-License-Identifier: AGPL-3.0-only

//! What the server does only after a second verification: Matrix's
//! user-interactive auth (UIA).
//!
//! The first answer to such a request names a session and the stages that
//! lead through it. A U社 server has the single stage `org.usir.reauth`,
//! whose credential the app gets from the server's second verification (C3
//! `reauth/start` and `reauth/verify`, purpose `matrix_uia`) for that
//! session. The request then goes out once more, with the credential.
//!
//! The server takes a credential once, and remembers that the session
//! passed. So the same request can be repeated when its answer got lost.

use matrix_sdk::ruma::UserId as MatrixUserId;
use matrix_sdk::ruma::api::client::uiaa::{AuthData, UiaaInfo};
use matrix_sdk::{HttpError, HttpResult};
use serde_json::{Map, Value, json};
use usir_types::crypto::ReauthCredential;
use usir_types::matrix::codes;
use usir_types::{ErrorKind, Result, UsirError};

use crate::error::http_error;

/// The Matrix UIA stage of the second verification (C3).
const REAUTH_STAGE: &str = "org.usir.reauth";

/// The session to start the second verification with, which the server asks
/// for with `error`; that error of `step` when it is another one.
pub(crate) fn session_of(step: &str, error: &HttpError) -> Result<String> {
    let info = error.as_uiaa_response().ok_or_else(|| http_error(step, error))?;
    info.session
        .clone()
        .filter(|_| offers_reauth(info))
        .ok_or_else(|| UsirError::unsupported("the server asks for another verification than org.usir.reauth"))
}

/// Whether `info` offers a flow of the single stage [`REAUTH_STAGE`].
fn offers_reauth(info: &UiaaInfo) -> bool {
    info.flows
        .iter()
        .any(|flow| matches!(flow.stages.as_slice(), [stage] if stage.as_str() == REAUTH_STAGE))
}

/// What `user` passes the UIA session `session` with.
pub(crate) fn auth(user: &MatrixUserId, session: &str, credential: &ReauthCredential) -> Result<AuthData> {
    let mut data = Map::new();
    data.insert("credential".to_owned(), Value::String(credential.expose().to_owned()));
    data.insert(
        "identifier".to_owned(),
        json!({ "type": "m.id.user", "user": user.as_str() }),
    );
    AuthData::new(REAUTH_STAGE, Some(session.to_owned()), data)
        .map_err(|e| UsirError::internal(format!("describe the second verification: {e}")))
}

/// How `step` went, the `answer` to a request with [`auth`].
pub(crate) fn outcome<T>(step: &str, answer: HttpResult<T>) -> Result<()> {
    match answer {
        Ok(_) => Ok(()),
        // Whether the server says why or only lists the stages again.
        Err(error) if error.as_uiaa_response().is_some() => Err(UsirError::new(
            ErrorKind::Forbidden,
            codes::REAUTH_REFUSED,
            "the server refused the credential of the second verification",
        )),
        Err(error) => Err(http_error(step, &error)),
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::client::uiaa::{AuthFlow, AuthType};

    use super::*;

    fn info(flows: &[&[&str]]) -> UiaaInfo {
        UiaaInfo::new(
            flows
                .iter()
                .map(|stages| AuthFlow::new(stages.iter().map(|stage| AuthType::from(*stage)).collect()))
                .collect(),
        )
    }

    #[test]
    fn only_the_single_reauth_stage_is_offered() {
        assert!(offers_reauth(&info(&[&["org.usir.reauth"]])));
        assert!(offers_reauth(&info(&[&["m.login.password"], &["org.usir.reauth"]])));
        assert!(!offers_reauth(&info(&[&["m.login.password"]])));
        assert!(!offers_reauth(&info(&[&["org.usir.reauth", "m.login.terms"]])));
        assert!(!offers_reauth(&info(&[])));
    }
}
