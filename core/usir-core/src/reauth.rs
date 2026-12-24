// SPDX-License-Identifier: AGPL-3.0-only

//! The second verification: before something that cannot be taken back, the
//! user shows once more that the account is theirs, the way they log in (C1
//! `Reauth`). The server gives a credential for that, which is good for one
//! [`Operation`], once, and for ten minutes.
//!
//! Only the [`Reauth`] that got the credential has it, in memory. When the
//! network fails at the operation itself, the same credential does for the
//! next try; once the server does not take it any more, the user starts
//! again.
//!
//! The user of a key identity has nothing to do here: its key signs, and the
//! app has asked them before.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;
use usir_security::oidc_nonce;
use usir_security::stored_key::StoredKey;
use usir_types::crypto::ReauthCredential;
use usir_types::error_codes::USIR_AUTH_REAUTH_INVALID;
use usir_types::matrix::codes as matrix_codes;
use usir_types::server_api::{CodeAddress, LoginService, ReauthProof, ReauthScope, ReauthSigner, Reauthenticated};
use usir_types::{Result, ServerApi, Timestamp, UserId, UsirError};

use crate::account::{LoginIdentity, State};
use crate::login::{
    CodeSent, Logins, SentCodes, ServicePrompt, Visit, expired, is_deleted, no_key, over, read_code, why_refused,
};

#[cfg(test)]
mod tests;

/// What a second verification is for.
#[async_trait]
pub trait Operation: Send + Sync {
    /// What the server has to give the credential for. Asked for each time
    /// that a verification starts.
    fn scope(&self) -> ReauthScope;

    /// Does it, now that the user has shown that the account is theirs.
    ///
    /// After an error this is called again with the same credential, unless
    /// that says that the server did not take the credential
    /// (`USIR_AUTH_REAUTH_INVALID`, or
    /// [`REAUTH_REFUSED`](matrix_codes::REAUTH_REFUSED)): then the user
    /// starts again. The server also has used it up when it did what was
    /// asked and its answer got lost, which is for this to find out.
    async fn run(&self, credential: &ReauthCredential) -> Result<()>;
}

/// See the module documentation. Nothing happens when it is dropped before
/// the user is verified.
pub struct Reauth {
    logins: Logins,
    server: Arc<dyn ServerApi>,
    user_id: UserId,
    identity: LoginIdentity,
    operation: Box<dyn Operation>,
    /// Held while a code or a token is being tried and while the operation
    /// runs.
    progress: Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    /// `None` until the first one is sent.
    sent: Option<SentCodes>,
    /// The way of the user to Google or Apple, and the verification at the
    /// server that it is for. `None` until they go there.
    visit: Option<(Arc<Visit>, [u8; 32])>,
    /// The user is verified, and the operation has not worked yet.
    verified: Option<Verified>,
    is_done: bool,
}

struct Verified {
    credential: ReauthCredential,
    until: Timestamp,
}

impl Logins {
    /// Has the user show once more that the account which is logged in here
    /// is theirs, and then does `operation`: gives the second verification,
    /// which goes on with it. `None` when it is done already: the key of a
    /// key identity has signed for it.
    ///
    /// Fails with `USIR_CLIENT_NO_SESSION` when nobody is logged in; with a
    /// key with `USIR_AUTH_KEY_SUPERSEDED`, with
    /// [`CLOCK_WRONG`](usir_security::stored_key::codes::CLOCK_WRONG), as
    /// [`StoredKey::read`] does, and as `operation` does. When the server
    /// says that the account was deleted (`M_USER_DEACTIVATED`), here or in
    /// the second verification, the account on this phone says so as well.
    pub async fn confirm(&self, operation: impl Operation + 'static) -> Result<Option<Reauth>> {
        let State { login, account, .. } = self.account().state();
        let identity = self.account().login_identity().await?;
        let (Some(login), Some(known), Some(identity)) = (login, account, identity) else {
            return Err(UsirError::no_session());
        };
        if identity == LoginIdentity::Key {
            self.sign_for(&operation, &known.user_id, &*login.server).await?;
            return Ok(None);
        }
        Ok(Some(Reauth {
            logins: self.clone(),
            server: login.server,
            user_id: known.user_id,
            identity,
            operation: Box::new(operation),
            progress: Mutex::default(),
        }))
    }

    /// Does `operation` for the key identity `user_id`, whose key signs for
    /// it on `server`.
    async fn sign_for(&self, operation: &dyn Operation, user_id: &UserId, server: &dyn ServerApi) -> Result<()> {
        let scope = operation.scope();
        let purpose = scope.purpose();
        let purpose = purpose.ok_or_else(|| UsirError::unsupported("no key signs for this"))?;
        let key = StoredKey::read(&*self.account().secrets()).await?;
        let key = key.filter(|key| key.user_id() == user_id).ok_or_else(no_key)?;
        let started = server.start_signed_reauth(&scope, user_id, ReauthSigner::Key).await?;
        let now = self.clock().now();
        let proof = ReauthProof::Key {
            reauth_id: started.reauth_id,
            signature: key.sign_reauth(&started.reauth_id, purpose, now)?,
        };
        let given = server.verify_reauth(&proof).await;
        let given = given.map_err(|error| why_refused(error, server, now));
        let given = self.heard(user_id, given).await?;
        operation.run(&given.credential).await
    }

    /// When the server says that the account `user_id` was deleted, it is
    /// here as well.
    async fn heard<T>(&self, user_id: &UserId, answer: Result<T>) -> Result<T> {
        if answer.as_ref().is_err_and(is_deleted) {
            self.account().deleted_at_server(user_id).await?;
        }
        answer
    }
}

impl Reauth {
    /// How the user shows it: with a code to this address, or with this
    /// Google or Apple account.
    pub fn identity(&self) -> &LoginIdentity {
        &self.identity
    }

    /// Sends a code to the address that the account logs in with. The codes
    /// add up and fail as those of [`Logins::send_code`] do.
    pub async fn send_code(&self) -> Result<CodeSent> {
        let to = match self.identity.clone() {
            LoginIdentity::Email { address } => CodeAddress::Email(address),
            LoginIdentity::Phone { number } => CodeAddress::Phone(number),
            LoginIdentity::Google { .. } | LoginIdentity::Apple { .. } | LoginIdentity::Key => {
                return Err(UsirError::invalid_input("this account does not log in with codes"));
            }
        };
        let (scope, server) = (self.operation.scope(), &*self.server);
        let (scope, user_id, address) = (&scope, &self.user_id, &to);
        let request = |answer| async move { server.start_code_reauth(scope, user_id, address, &answer).await };
        let new = self.logins.new_code(server, to.method(), request).await?;
        let mut progress = self.progress.lock().await;
        Ok(progress.sent.get_or_insert_default().add(new))
    }

    /// Verifies the user with a code that [`Self::send_code`] sent, and does
    /// the operation. `login_guard` is the login passphrase, once the server
    /// has asked for it.
    ///
    /// Fails as [`Logins::log_in_with_code`] does and as the operation does.
    /// After the latter the user stays verified: called again, this only
    /// tries the operation again, whatever `code` is.
    pub async fn verify_code(&self, code: &str, login_guard: Option<&str>) -> Result<()> {
        let mut progress = self.progress.lock().await;
        let now = self.logins.clock().now();
        if progress.is_open(now) {
            let sent = progress.sent.as_mut();
            let sent = sent.ok_or_else(|| UsirError::invalid_input("no code was sent"))?;
            let code = read_code(code)?;
            let (server, code) = (&*self.server, &code);
            let ask = |session| async move {
                let proof = ReauthProof::Code {
                    session,
                    code: code.clone(),
                    login_guard: login_guard.map(str::to_owned),
                };
                server.verify_reauth(&proof).await
            };
            let given = sent.try_each(now, ask).await;
            progress.verified = Some(self.verified(now, given).await?);
        }
        self.go_on(&mut progress).await
    }

    /// Sends the user to Google or Apple, to log in there to the account that
    /// this one logs in with, as [`Logins::start_service_login`] does.
    pub async fn start_service(&self) -> Result<ServicePrompt> {
        let service = match self.identity {
            LoginIdentity::Google { .. } => LoginService::Google,
            LoginIdentity::Apple { .. } => LoginService::Apple,
            LoginIdentity::Email { .. } | LoginIdentity::Phone { .. } | LoginIdentity::Key => {
                return Err(UsirError::invalid_input(
                    "this account does not log in with Google or Apple",
                ));
            }
        };
        let (scope, signer) = (self.operation.scope(), ReauthSigner::Service(service));
        let started = self.server.start_signed_reauth(&scope, &self.user_id, signer).await?;
        let nonce = oidc_nonce::reauth_nonce(&started.reauth_id, &self.server.address().name);
        let (visit, prompt) = self.logins.begin_visit(service, nonce)?;
        self.progress.lock().await.visit = Some((visit, started.reauth_id));
        Ok(prompt)
    }

    /// Verifies the user with what Google or Apple answered, and does the
    /// operation. `id_token` as in [`Logins::log_in_with_service`].
    ///
    /// Fails with `USIR_AUTH_REAUTH_WRONG_ACCOUNT` for another account there
    /// than the one of this account, with the other errors of
    /// [`Logins::log_in_with_service`] that are about the token, after all of
    /// which the user has to go there again ([`Self::start_service`]), and as
    /// the operation does, as [`Self::verify_code`].
    pub async fn verify_with_service(&self, id_token: Option<&str>) -> Result<()> {
        let mut progress = self.progress.lock().await;
        let now = self.logins.clock().now();
        if progress.is_open(now) {
            let visit = progress.visit.as_ref();
            let (visit, reauth_id) =
                visit.ok_or_else(|| UsirError::invalid_input("the user has not been to Google or Apple"))?;
            let proof = ReauthProof::Service {
                reauth_id: *reauth_id,
                id_token: visit.token(id_token)?.to_string(),
            };
            let given = self.server.verify_reauth(&proof).await;
            progress.verified = Some(self.verified(now, given).await?);
        }
        self.go_on(&mut progress).await
    }

    /// The server has answered to what it was asked at `asked`.
    async fn verified(&self, asked: Timestamp, answer: Result<Reauthenticated>) -> Result<Verified> {
        let given = self.logins.heard(&self.user_id, answer).await?;
        Ok(Verified {
            credential: given.credential,
            until: asked.saturating_add(given.valid_for),
        })
    }

    /// Does what the user has been verified for, unless it is done.
    async fn go_on(&self, progress: &mut Progress) -> Result<()> {
        if progress.is_done {
            return Ok(());
        }
        let Some(verified) = &progress.verified else {
            return Err(UsirError::internal("nobody is verified"));
        };
        let done = self.operation.run(&verified.credential).await;
        match &done {
            Ok(()) => {
                progress.verified = None;
                progress.is_done = true;
            }
            Err(error) if is_refused(error) => {
                progress.verified = None;
                let again = match self.identity {
                    LoginIdentity::Google { .. } | LoginIdentity::Apple { .. } => over,
                    LoginIdentity::Email { .. } | LoginIdentity::Phone { .. } | LoginIdentity::Key => expired,
                };
                return Err(again("the server does not take the verification any more"));
            }
            Err(_) => {}
        }
        done
    }
}

impl Progress {
    /// Whether the user still has to show that the account is theirs.
    fn is_open(&mut self, now: Timestamp) -> bool {
        self.verified.take_if(|verified| now >= verified.until);
        self.verified.is_none() && !self.is_done
    }
}

/// Whether the server did not take the credential of a second verification.
fn is_refused(error: &UsirError) -> bool {
    [USIR_AUTH_REAUTH_INVALID, matrix_codes::REAUTH_REFUSED].contains(&error.code.as_str())
}
