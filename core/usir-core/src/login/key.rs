// SPDX-License-Identifier: AGPL-3.0-only

//! Signing up and logging in with a key identity (WP4). No code is sent: the
//! server gives a challenge, and whoever has the key signs it. The signature
//! counts for ten minutes and on the server whose name is in it, so the name
//! is the one that the user chose and [`Logins::server`] has checked.
//!
//! Only the key that this phone has made can make an account, and only once
//! the user has a backup of it. Every other one is of an account that is
//! there, or of none: the 12 words of a wallet pass for a mnemonic too.

use usir_security::key_login;
use usir_security::stored_key::{StoredKey, codes};
use usir_types::error::codes as error_codes;
use usir_types::error_codes::USIR_AUTH_KEY_SIGNATURE_INVALID;
use usir_types::identity::codes as identity_codes;
use usir_types::server_api::{ChallengeAnswer, KeyLogin, LoginMethod, LoginResult};
use usir_types::{ErrorKind, Result, ServerApi, Timestamp, UsirError};

use super::{Logins, cancelled};
use crate::account::LoginIdentity;

#[cfg(test)]
mod tests;

/// What a login may come to.
#[derive(Clone, Copy)]
enum Aim<'a> {
    /// The account that is there.
    LogIn,
    /// Or a new one, with this invite code.
    SignUp(Option<&'a str>),
}

impl Logins {
    /// Registers the key that waits on this phone, and logs in to it. When
    /// the server has the account already, because its answer got lost or
    /// the login was not completed, this only logs in.
    ///
    /// Fails with `NotFound` `NO_KEY_IDENTITY` when none waits, and with
    /// [`BACKUP_UNCHECKED`](codes::BACKUP_UNCHECKED) until the user has a
    /// backup of it. The server's errors are those of
    /// [`ServerApi::verify_key`], and [`CLOCK_WRONG`](codes::CLOCK_WRONG)
    /// takes the place of the one for a signature when that is the reason.
    pub async fn register_key(&self, invite_code: Option<&str>) -> Result<()> {
        let begun = self.state().begin();
        let key = self.inner.account.waiting_key().await?.ok_or_else(no_key)?;
        if !key.is_backed_up() {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::BACKUP_UNCHECKED,
                "the user has not shown yet that they have a backup of the key",
            ));
        }
        let invite_code = invite_code.map(str::trim).filter(|code| !code.is_empty());
        let aim = match key.is_new() {
            true => Aim::SignUp(invite_code),
            false => Aim::LogIn,
        };
        self.log_in_as(begun, key, aim).await
    }

    /// Logs in again to the key identity that is on this phone, without its
    /// backup. Fails with `NotFound` `NO_KEY_IDENTITY` when this is not open
    /// to the user ([`Account::key_to_log_in_again`]), and otherwise as
    /// [`Self::log_in_with_key`].
    ///
    /// [`Account::key_to_log_in_again`]: crate::Account::key_to_log_in_again
    pub async fn log_in_again_with_key(&self) -> Result<()> {
        let begun = self.state().begin();
        let key = self.inner.account.key_to_log_in_again().await?;
        self.log_in_as(begun, key.ok_or_else(no_key)?, Aim::LogIn).await
    }

    /// Logs in with a key that the user has brought along, as words or in a
    /// file. Never makes an account: fails with
    /// `USIR_AUTH_KEY_NOT_REGISTERED` when the server has none for it.
    /// Otherwise fails as [`Account::may_enter_with_key`] and as
    /// [`Self::register_key`].
    ///
    /// [`Account::may_enter_with_key`]: crate::Account::may_enter_with_key
    pub async fn log_in_with_key(&self, key: StoredKey) -> Result<()> {
        let begun = self.state().begin();
        let server = self.server(key.server_name()).await?;
        self.inner.account.may_enter_with_key(server.address(), &key).await?;
        self.log_in_as(begun, key, Aim::LogIn).await
    }

    /// The login number `begun`, with `key`.
    async fn log_in_as(&self, begun: u64, key: StoredKey, aim: Aim<'_>) -> Result<()> {
        let server = self.server(key.server_name()).await?;
        let granted = match aim {
            Aim::LogIn => self.verify_key(&*server, &key, aim, None).await,
            // The server looks at the puzzle only when the account is new.
            Aim::SignUp(_) => {
                let (server, key) = (&*server, &key);
                let request = |answer| self.verify_key(server, key, aim, Some(answer));
                self.with_human_check(server, LoginMethod::Key, request).await
            }
        };
        let account = &self.inner.account;
        let granted = match granted {
            Ok(granted) => granted,
            Err(error) => {
                let here = account.state().account;
                let is_here = here.is_some_and(|known| known.user_id == *key.user_id());
                if is_here && error.code == error_codes::M_USER_DEACTIVATED {
                    account.deleted_at_server(&LoginIdentity::Key).await?;
                }
                return Err(error);
            }
        };
        {
            let mut state = self.state();
            if state.begun != begun {
                return Err(cancelled());
            }
            // One with codes that is still being tried is over with that.
            state.under_way = None;
        }
        account.enter_with_key(server.address(), &granted, key).await
    }

    /// Signs a challenge of `server` with `key`.
    async fn verify_key(
        &self,
        server: &dyn ServerApi,
        key: &StoredKey,
        aim: Aim<'_>,
        answer: Option<ChallengeAnswer>,
    ) -> Result<LoginResult> {
        let challenge = server.key_challenge(None).await?.challenge;
        let now = self.inner.clock.now();
        let login = KeyLogin {
            public_key: key.public_key(),
            // The server knows whose the key is.
            user_id: None,
            signature: key.sign_login(&challenge, now)?,
            login_only: matches!(aim, Aim::LogIn),
            answer,
            invite_code: match aim {
                Aim::SignUp(Some(code)) => Some(code.to_owned()),
                Aim::SignUp(None) | Aim::LogIn => None,
            },
        };
        let answer = server.verify_key(&login).await;
        answer.map_err(|error| why_refused(error, server, now))
    }
}

/// Why `server` did not take a signature that a key made when the clock of
/// this phone was at `now`: `error`, or [`CLOCK_WRONG`](codes::CLOCK_WRONG)
/// when that is the reason.
pub(crate) fn why_refused(error: UsirError, server: &dyn ServerApi, now: Timestamp) -> UsirError {
    let is_off = |there| !key_login::is_in_time(now, there);
    match error.code.as_str() {
        USIR_AUTH_KEY_SIGNATURE_INVALID if server.server_time().is_some_and(is_off) => UsirError::new(
            ErrorKind::Conflict,
            codes::CLOCK_WRONG,
            "the clock of this phone is too far from the server's",
        ),
        _ => error,
    }
}

pub(crate) fn no_key() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        identity_codes::NO_KEY_IDENTITY,
        "no key on this phone to log in with",
    )
}
