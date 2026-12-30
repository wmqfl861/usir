// SPDX-License-Identifier: AGPL-3.0-only

//! Logging in with a Google or an Apple account, for a login here and for a
//! second verification. The service signs an identity token for the user,
//! which the server checks (C3 `auth/oidc`). This phone only sees to it that
//! the token is of use for nothing else: the nonce in it is made from what
//! this server gave for this one time (C7 `oidc-nonce.md`).
//!
//! The component that some phones have for the service gives the token to the
//! app. On all others the user goes to a page in the browser, and what the
//! service answers comes back as a link (C7 `links.md`). Any website can make
//! such a link, so one counts only with the random `state` that went to that
//! page, and only the first with it.
//!
//! Who can read the link on its way, such as another app that opens our
//! links, could still have put another account's token in it. That is why the
//! app shows whose account it is before a login.

use std::sync::{Arc, OnceLock};

use serde::Deserialize;
use usir_security::links::{OidcCallback, OidcOutcome, STATE_BYTES, Site};
use usir_security::{b64, oidc_nonce};
use usir_types::error_codes::{
    USIR_AUTH_CHALLENGE_REQUIRED, USIR_AUTH_INVITE_CODE_INVALID, USIR_AUTH_INVITE_CODE_REQUIRED,
    USIR_AUTH_METHOD_DISABLED, USIR_AUTH_OIDC_NONCE_MISMATCH,
};
use usir_types::server_api::{LoginResult, LoginService, ServiceLogin, ServiceNonce};
use usir_types::{ErrorKind, Result, ServerApi, UsirError};
use zeroize::Zeroizing;

use super::{LoginOutcome, Logins, OpenLogin, Way, address, cancelled, codes, other_account};
use crate::account::LoginIdentity;

#[cfg(test)]
mod tests;

/// How a server refuses somebody whom it does not know, although their token
/// is right: it makes no new accounts, or needs something more for one. Those
/// that it knows it lets in, as it has given a nonce for their service.
const UNKNOWN_HERE: [&str; 4] = [
    USIR_AUTH_METHOD_DISABLED,
    USIR_AUTH_INVITE_CODE_REQUIRED,
    USIR_AUTH_INVITE_CODE_INVALID,
    USIR_AUTH_CHALLENGE_REQUIRED,
];

/// What the user logs in to Google or Apple with (C1 `ServicePrompt`).
#[derive(Clone, PartialEq, Eq)]
pub struct ServicePrompt {
    /// What the component of this phone has to put into the token.
    pub nonce: String,
    /// The page in the browser.
    pub url: String,
}

/// What came back with a link from the page of Google or Apple.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceAnswer {
    /// The email address of the account that the user has there, if the
    /// token says.
    pub email: Option<String>,
}

/// The way of the user to Google or Apple and back.
pub(crate) struct Visit {
    pub(super) service: LoginService,
    /// What the link that comes back has to have.
    pub(super) state: String,
    /// The token in it.
    answer: OnceLock<Zeroizing<String>>,
}

impl Visit {
    /// A way to `service` whose answer has `state`.
    pub(super) fn new(service: LoginService, state: String) -> Self {
        Self {
            service,
            state,
            answer: OnceLock::new(),
        }
    }

    /// Whether a link has come back with a token.
    pub(super) fn is_answered(&self) -> bool {
        self.answer.get().is_some()
    }

    /// The page of the service for a token with `nonce`.
    pub(super) fn page(&self, nonce: &str) -> String {
        Site::OFFICIAL.login_page(self.service, nonce, &self.state)
    }

    /// What the user has come back with: `given`, the token that a component
    /// of this phone gave, or else the one that came with a link.
    pub(crate) fn token(&self, given: Option<&str>) -> Result<Zeroizing<String>> {
        let token = given.map(|token| Zeroizing::new(token.to_owned()));
        let token = token.or_else(|| self.answer.get().cloned());
        token.ok_or_else(|| UsirError::invalid_input("Google or Apple has not answered"))
    }

    /// The account that `token` is for.
    fn identity(&self, token: &str) -> LoginIdentity {
        let email = email_in(token);
        match self.service {
            LoginService::Google => LoginIdentity::Google { email },
            LoginService::Apple => LoginIdentity::Apple { email },
        }
    }
}

impl Logins {
    /// Starts logging in on `server` with an account at `service`. Fails with
    /// `USIR_AUTH_METHOD_DISABLED`, and with `Cancelled` when the user has
    /// begun another login before the server has answered.
    pub async fn start_service_login(&self, server: &str, service: LoginService) -> Result<ServicePrompt> {
        let begun = self.state().begin();
        let server = self.server(server).await?;
        let asked = self.clock().now();
        let ServiceNonce {
            server_nonce,
            valid_for,
        } = server.service_nonce(service).await?;
        let nonce = oidc_nonce::login_nonce(&server_nonce, &server.address().name);
        let (visit, prompt) = self.new_visit(service, nonce)?;
        {
            let mut state = self.state();
            if state.begun != begun {
                return Err(cancelled());
            }
            state.visit = Arc::downgrade(&visit);
            let way = Way::Service {
                visit,
                server_nonce,
                until: asked.saturating_add(valid_for),
            };
            state.under_way = Some(OpenLogin::new(server, way));
        }
        // The app may not live to see the user come back from the browser.
        self.keep().await;
        Ok(prompt)
    }

    /// The user goes to `service`, for a token with this `nonce`. The next
    /// link from there is for this visit, unless the caller drops it.
    pub(crate) fn begin_visit(
        &self,
        service: LoginService,
        nonce: Option<String>,
    ) -> Result<(Arc<Visit>, ServicePrompt)> {
        let (visit, prompt) = self.new_visit(service, nonce)?;
        self.state().visit = Arc::downgrade(&visit);
        Ok((visit, prompt))
    }

    fn new_visit(&self, service: LoginService, nonce: Option<String>) -> Result<(Arc<Visit>, ServicePrompt)> {
        let nonce = nonce.ok_or_else(|| UsirError::internal("a server without a proper name"))?;
        let mut state = [0; STATE_BYTES];
        self.account().rng().fill_bytes(&mut state);
        let visit = Arc::new(Visit::new(service, b64::encode(&state)));
        let url = visit.page(&nonce);
        Ok((visit, ServicePrompt { nonce, url }))
    }

    /// Google or Apple has sent the user back to the app with a link. Keeps
    /// the token in it for the login or the second verification that waits for
    /// it; `None` when there is none.
    ///
    /// Fails with [`SERVICE_FAILED`](codes::SERVICE_FAILED) when the user has
    /// not logged in there, for example because they cancelled it. They can
    /// still do it on the same page.
    pub async fn service_answered(&self, callback: OidcCallback) -> Result<Option<ServiceAnswer>> {
        // The link may be what has just started the app.
        self.take_up().await;
        let visit = self.state().visit.upgrade();
        let waits = |visit: &Arc<Visit>| visit.state == callback.state && visit.answer.get().is_none();
        let Some(visit) = visit.filter(waits) else {
            return Ok(None);
        };
        match callback.outcome {
            OidcOutcome::IdToken(token) => {
                let email = email_in(&token);
                if visit.answer.set(token).is_err() {
                    return Ok(None);
                }
                // No other answer counts from now on, also after a restart.
                self.keep().await;
                Ok(Some(ServiceAnswer { email }))
            }
            OidcOutcome::Error(_) => Err(UsirError::new(
                ErrorKind::Unavailable,
                codes::SERVICE_FAILED,
                "Google or Apple sent the user back without a token",
            )),
        }
    }

    /// Logs in with the account at Google or Apple that the user has logged
    /// in to, or signs up. `id_token` is what a component of this phone gave;
    /// `None` for what came with a link ([`Self::service_answered`]). Ends in
    /// [`Account::enter`](crate::Account::enter), whose errors this can fail
    /// with too: called again with the same, it goes on from there.
    ///
    /// On a phone with an account this never signs up: a new one is not the
    /// one that is there.
    pub async fn log_in_with_service(&self, id_token: Option<&str>, invite_code: Option<&str>) -> Result<LoginOutcome> {
        let login = self.state().under_way.clone();
        let Some((
            login,
            Way::Service {
                visit, server_nonce, ..
            },
        )) = login.as_ref().map(|login| (login, &login.way))
        else {
            return Err(UsirError::invalid_input("no login with Google or Apple has begun"));
        };
        let token = visit.token(id_token)?;
        let invite_code = invite_code.map(str::trim).filter(|code| !code.is_empty());
        let request = ServiceLogin {
            service: visit.service,
            id_token: token.to_string(),
            server_nonce: *server_nonce,
            answer: None,
            invite_code: invite_code.map(str::to_owned),
        };
        let ask = self.show_token(&*login.server, request);
        self.finish(login, &visit.identity(&token), &token, ask, over).await
    }

    /// Has `server` look at a token. It asks for the answer to a puzzle only
    /// when the account is new.
    async fn show_token(&self, server: &dyn ServerApi, login: ServiceLogin) -> Result<LoginResult> {
        let refusal = match server.log_in_with_service(&login).await {
            Err(refusal) if UNKNOWN_HERE.contains(&refusal.code.as_str()) => refusal,
            answer => return answer,
        };
        if self.account().state().account.is_some() {
            return Err(other_account());
        }
        if refusal.code != USIR_AUTH_CHALLENGE_REQUIRED {
            return Err(refusal);
        }
        let sign_up = |answer| {
            let login = ServiceLogin {
                answer: Some(answer),
                ..login.clone()
            };
            async move { server.log_in_with_service(&login).await }
        };
        self.with_human_check(server, login.service.into(), sign_up).await
    }
}

/// The user has to go to Google or Apple once more.
pub(crate) fn over(why: &'static str) -> UsirError {
    UsirError::new(ErrorKind::Unauthorized, USIR_AUTH_OIDC_NONCE_MISMATCH, why)
}

/// The email address of the account that `token` is for, to show and to
/// remember: whether the token is right, the server says. One with letters
/// that could pass for others is left out, as the user could not tell whose
/// it is.
fn email_in(token: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Claims {
        email: String,
    }
    let claims = b64::decode(token.split('.').nth(1)?)?;
    let claims: Claims = serde_json::from_slice(&claims).ok()?;
    // What a user types would be put right, such as full-width letters.
    if !claims.email.is_ascii() {
        return None;
    }
    address::email(&claims.email)
}
