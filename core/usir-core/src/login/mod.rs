// SPDX-License-Identifier: AGPL-3.0-only

//! [`Logins`]: signing up and logging in, from the name of a server to an
//! account on this phone (C1 `AuthApi`, which describes the steps as the app
//! takes them).
//!
//! What the server gives at the end goes to [`Account::enter`]. Until then
//! nothing is written down: whoever closes the app starts again.
//!
//! One login is under way at a time. Another one takes its place once it has
//! got as far, so that a mistake in an address does not cost the codes that
//! are on their way.
//!
//! `key` has the logins with a key identity, which need no code.

mod address;
mod human_check;
mod key;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use usir_types::error::codes as error_codes;
use usir_types::error_codes::{
    USIR_AUTH_CHALLENGE_INVALID, USIR_AUTH_CODE_EXPIRED, USIR_AUTH_CODE_INVALID, USIR_AUTH_DELIVERY_FAILED,
    USIR_AUTH_DELIVERY_LIMIT_EXCEEDED, USIR_AUTH_LOGIN_GUARD_INVALID, USIR_AUTH_LOGIN_GUARD_REQUIRED,
};
use usir_types::server_api::{ChallengeAnswer, CodeAddress, CodeSession, LoginMethod, LoginResult, ServerInfo};
use usir_types::{Clock, ErrorKind, Result, ServerApi, Servers, Timestamp, UsirError};

pub use self::human_check::HumanCheck;
use crate::account::{Account, LoginIdentity};

/// Client codes of a login, never sent by a server. Those of finding the
/// server are in [`usir_types::server_api::codes`].
pub mod codes {
    /// What the user typed is no address that a code can be sent to.
    pub const ADDRESS_INVALID: &str = "USIR_LOGIN_ADDRESS_INVALID";
    /// The login is for another account than the one on this phone.
    pub const OTHER_ACCOUNT: &str = "USIR_LOGIN_OTHER_ACCOUNT";

    /// Every code of this module.
    pub const ALL: &[&str] = &[ADDRESS_INVALID, OTHER_ACCOUNT];
}

/// A code is on its way (C1 `CodeSent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeSent {
    /// How long it counts.
    pub valid_for: Duration,
    /// How long to wait before asking for another one.
    pub resend_after: Duration,
}

/// What logging in ended with (C1 `LoginOutcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginOutcome {
    /// A new account.
    NewAccount,
    /// An account that was there.
    ExistingAccount,
}

/// See the module documentation. A clone shares everything.
#[derive(Clone)]
pub struct Logins {
    inner: Arc<Inner>,
}

struct Inner {
    account: Account,
    servers: Arc<dyn Servers>,
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The servers that were found since the app started, by their names.
    found: BTreeMap<String, Arc<dyn ServerApi>>,
    human_check: Option<HumanCheck>,
    under_way: Option<Arc<CodeLogin>>,
    /// How many logins the user has begun. The latest is the one that they
    /// are waiting for.
    begun: u64,
}

impl State {
    /// The user begins another login. Gives its number.
    fn begin(&mut self) -> u64 {
        self.begun += 1;
        self.begun
    }
}

/// A login with codes to one address.
struct CodeLogin {
    server: Arc<dyn ServerApi>,
    to: CodeAddress,
    /// Held while a code is being tried.
    progress: tokio::sync::Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    /// The codes that were sent and are not over, the latest at the end.
    sent: Vec<SentCode>,
    /// What the server answered to the right code. With that the same code
    /// gets the user in once more when something fails after it.
    granted: Option<Granted>,
}

struct SentCode {
    session: CodeSession,
    until: Timestamp,
    /// The user has given this one, and the server asks for the login
    /// passphrase as well.
    is_right: bool,
}

struct Granted {
    code: String,
    login: LoginResult,
    until: Timestamp,
}

impl Logins {
    /// Logins that end in `account`. `servers` and `clock` are those that it
    /// was opened with.
    pub fn new(account: &Account, servers: Arc<dyn Servers>, clock: Arc<dyn Clock>) -> Self {
        Self {
            inner: Arc::new(Inner {
                account: account.clone(),
                servers,
                clock,
                state: Mutex::default(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Finds the server called `name`, as the user typed it, and gives what
    /// it says about itself now. Fails like [`Servers::find`].
    pub async fn server_info(&self, name: &str) -> Result<ServerInfo> {
        let found = self.inner.servers.find(name).await?;
        let name = found.api.address().name.clone();
        self.state().found.insert(name, found.api);
        Ok(found.info)
    }

    /// The server called `name`, without a login: the one that
    /// [`Self::server_info`] found, else it is looked up now. That it goes by
    /// this name has been checked either way.
    pub async fn server(&self, name: &str) -> Result<Arc<dyn ServerApi>> {
        if let Some(found) = self.state().found.get(name) {
            return Ok(Arc::clone(found));
        }
        let info = self.server_info(name).await?;
        let found = self.state().found.get(&info.server_name).cloned();
        found.ok_or_else(|| UsirError::internal("a server that was found just now"))
    }

    /// Solves a puzzle of the server called `server` ahead of time. When one
    /// for the same server and `method` is being solved, or its answer waits,
    /// this gives that one; it takes the place of any other.
    pub async fn prepare_human_check(&self, server: &str, method: LoginMethod) -> Result<HumanCheck> {
        let server = self.server(server).await?;
        self.human_check(&*server, method).await
    }

    async fn human_check(&self, server: &dyn ServerApi, method: LoginMethod) -> Result<HumanCheck> {
        let name = &server.address().name;
        let now = self.inner.clock.now();
        let waiting = self.state().human_check.clone();
        if let Some(waiting) = waiting.filter(|check| check.is_for(name, method, now)) {
            return Ok(waiting);
        }
        let new = HumanCheck::start(server, method, &self.inner.clock).await?;
        if let Some(old) = self.state().human_check.replace(new.clone()) {
            old.stop();
        }
        Ok(new)
    }

    /// Does `request`, which goes with the answer to a puzzle of `server` for
    /// `method`: the one that waits, else one that is solved now. When the
    /// server does not take that one any more, once more with another.
    pub async fn with_human_check<T, F>(
        &self,
        server: &dyn ServerApi,
        method: LoginMethod,
        request: impl Fn(ChallengeAnswer) -> F,
    ) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let mut again = true;
        loop {
            let check = self.human_check(server, method).await?;
            let answer = check.answer().await?;
            // Nobody else gets the same one meanwhile.
            self.state().human_check.take_if(|waiting| waiting.is(&check));
            let result = request(answer).await;
            let Err(error) = &result else { return result };
            match error.code.as_str() {
                USIR_AUTH_CHALLENGE_INVALID if again => again = false,
                USIR_AUTH_CHALLENGE_INVALID | USIR_AUTH_DELIVERY_LIMIT_EXCEEDED | USIR_AUTH_DELIVERY_FAILED => {
                    return result;
                }
                // The server has not looked at it, as far as this phone can
                // tell, so it is good for the next time.
                _ => {
                    self.state().human_check.get_or_insert(check);
                    return result;
                }
            }
        }
    }

    /// Sends a code to `to`, to log in on `server` or to sign up with
    /// `invite_code`. Codes for the same address add up; one for another
    /// address starts another login.
    pub async fn send_code(&self, server: &str, to: &CodeAddress, invite_code: Option<&str>) -> Result<CodeSent> {
        let to = address::read_address(to)?;
        let server = self.server(server).await?;
        let invite_code = invite_code.map(str::trim).filter(|code| !code.is_empty());
        let asked = self.inner.clock.now();
        let (api, address) = (&*server, &to);
        let request = |answer| async move { api.send_code(address, &answer, invite_code).await };
        let sent = self.with_human_check(api, to.method(), request).await;
        let sent = sent.map_err(|error| match error.code.as_str() {
            error_codes::M_INVALID_PARAM => address::invalid(),
            _ => error,
        })?;
        let login = {
            let mut state = self.state();
            let same = state
                .under_way
                .take_if(|login| login.to == to && login.server.address().name == server.address().name);
            let login = same.unwrap_or_else(|| {
                state.begin();
                Arc::new(CodeLogin {
                    server,
                    to,
                    progress: tokio::sync::Mutex::default(),
                })
            });
            Arc::clone(state.under_way.insert(login))
        };
        login.progress.lock().await.sent.push(SentCode {
            session: sent.session,
            until: asked.saturating_add(sent.valid_for),
            is_right: false,
        });
        Ok(CodeSent {
            valid_for: sent.valid_for,
            resend_after: sent.resend_after,
        })
    }

    /// Logs in with a code that [`Self::send_code`] sent, or signs up.
    /// `login_guard` is the login passphrase, once the server has asked for
    /// it. Ends in [`Account::enter`], whose errors this can fail with too:
    /// called again with the same code, it goes on from there.
    pub async fn log_in_with_code(&self, code: &str, login_guard: Option<&str>) -> Result<LoginOutcome> {
        let login = self.state().under_way.clone();
        let login = login.ok_or_else(|| UsirError::invalid_input("no code was sent"))?;
        let code = address::read_code(code)?;
        let address = login.server.address();
        let identity = match login.to.clone() {
            CodeAddress::Email(address) => LoginIdentity::Email { address },
            CodeAddress::Phone(number) => LoginIdentity::Phone { number },
        };
        self.inner.account.may_enter(address, None, &identity)?;

        let mut progress = login.progress.lock().await;
        let now = self.inner.clock.now();
        let known = progress
            .granted
            .take_if(|granted| granted.code == code && now < granted.until);
        let is_retry = known.is_some();
        let granted = match known {
            Some(granted) => granted.login,
            None => match login.try_code(&mut progress, &code, login_guard, now).await {
                Ok(granted) => granted,
                Err(error) => {
                    if error.code == error_codes::M_USER_DEACTIVATED {
                        self.inner.account.deleted_at_server(&identity).await?;
                    }
                    return Err(error);
                }
            },
        };
        let is_under_way = |state: &State| state.under_way.as_ref().is_some_and(|other| Arc::ptr_eq(other, &login));
        if !is_under_way(&self.state()) {
            return Err(cancelled());
        }
        match self.inner.account.enter(address, &granted, &identity).await {
            Ok(()) => {
                self.state().under_way.take_if(|other| Arc::ptr_eq(other, &login));
                Ok(match granted.new_account {
                    true => LoginOutcome::NewAccount,
                    false => LoginOutcome::ExistingAccount,
                })
            }
            Err(error) if error.code == codes::OTHER_ACCOUNT => {
                self.state().under_way.take_if(|other| Arc::ptr_eq(other, &login));
                Err(error)
            }
            // The first time, its answer was lost: the server had taken the
            // login token.
            Err(error) if is_retry && error.kind == ErrorKind::Forbidden => Err(UsirError::new(
                ErrorKind::InvalidInput,
                USIR_AUTH_CODE_EXPIRED,
                "the code has been used",
            )),
            Err(error) => {
                progress.granted = Some(Granted {
                    code,
                    until: now.saturating_add(granted.valid_for),
                    login: granted,
                });
                Err(error)
            }
        }
    }
}

impl CodeLogin {
    /// Asks the server about `code`, which can be any of those that were
    /// sent: they may arrive late, and in another order.
    async fn try_code(
        &self,
        progress: &mut Progress,
        code: &str,
        login_guard: Option<&str>,
        now: Timestamp,
    ) -> Result<LoginResult> {
        progress.granted = None;
        progress.sent.retain(|sent| now < sent.until);
        let mut refused = UsirError::new(
            ErrorKind::InvalidInput,
            USIR_AUTH_CODE_EXPIRED,
            "no code counts any more",
        );
        // The one that is known to be right first, then from the latest on.
        let mut order: Vec<_> = progress.sent.iter().map(|sent| sent.session.clone()).rev().collect();
        if let Some(right) = progress.sent.iter().find(|sent| sent.is_right) {
            order.retain(|session| *session != right.session);
            order.insert(0, right.session.clone());
        }
        for session in order {
            let error = match self.server.verify_code(&session, code, login_guard).await {
                Ok(login) => {
                    progress.sent.retain(|sent| sent.session != session);
                    return Ok(login);
                }
                Err(error) => error,
            };
            match error.code.as_str() {
                USIR_AUTH_CODE_EXPIRED => progress.sent.retain(|sent| sent.session != session),
                USIR_AUTH_CODE_INVALID => {
                    // The user has as many tries as the code with the most.
                    if refused.code == USIR_AUTH_CODE_EXPIRED || tries_left(&error) > tries_left(&refused) {
                        refused = error;
                    }
                }
                USIR_AUTH_LOGIN_GUARD_REQUIRED | USIR_AUTH_LOGIN_GUARD_INVALID => {
                    for sent in &mut progress.sent {
                        sent.is_right = sent.session == session;
                    }
                    return Err(error);
                }
                _ => return Err(error),
            }
        }
        Err(refused)
    }
}

fn cancelled() -> UsirError {
    UsirError::new(
        ErrorKind::Cancelled,
        error_codes::CANCELLED,
        "another login has taken the place of this one",
    )
}

fn tries_left(error: &UsirError) -> Option<i64> {
    error.params.as_ref().and_then(|params| params.attempts_left)
}
