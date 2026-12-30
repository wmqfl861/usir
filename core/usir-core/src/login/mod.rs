// SPDX-License-Identifier: AGPL-3.0-only

//! [`Logins`]: signing up and logging in, from the name of a server to an
//! account on this phone (C1 `AuthApi`, which describes the steps as the app
//! takes them).
//!
//! What the server gives at the end goes to [`Account::enter`].
//!
//! One login is under way at a time. Another one takes its place once it has
//! got as far, so that a mistake in an address does not cost the codes that
//! are on their way. When the app is closed meanwhile, `kept` has what it
//! takes to go on with it.
//!
//! `key` has the logins with a key identity, and `service` those with a
//! Google or an Apple account, which need no code.

mod address;
mod deletion;
mod guard;
mod human_check;
mod kept;
mod key;
mod removal;
mod sent_codes;
mod service;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use usir_types::error::codes as error_codes;
use usir_types::error_codes::{
    USIR_AUTH_CHALLENGE_INVALID, USIR_AUTH_DELIVERY_FAILED, USIR_AUTH_DELIVERY_LIMIT_EXCEEDED,
};
use usir_types::server_api::{self, ChallengeAnswer, CodeAddress, LoginMethod, LoginResult, ServerInfo};
use usir_types::{Clock, ErrorKind, Result, ServerApi, Servers, Timestamp, UsirError};
use zeroize::Zeroizing;

pub(crate) use self::address::read_code;
pub use self::human_check::HumanCheck;
pub use self::kept::LoginUnderWay;
pub(crate) use self::key::no_key;
use self::sent_codes::NewCode;
pub(crate) use self::sent_codes::{SentCodes, expired};
pub use self::service::{ServiceAnswer, ServicePrompt};
pub(crate) use self::service::{Visit, over};
use crate::account::{Account, LoginIdentity};

/// Client codes of a login, never sent by a server. Those of finding the
/// server are in [`usir_types::server_api::codes`].
pub mod codes {
    /// What the user typed is no address that a code can be sent to.
    pub const ADDRESS_INVALID: &str = "USIR_LOGIN_ADDRESS_INVALID";
    /// Google or Apple sent the user back without having logged them in.
    pub const SERVICE_FAILED: &str = "USIR_LOGIN_SERVICE_FAILED";
    /// The login is for another account than the one on this phone.
    pub const OTHER_ACCOUNT: &str = "USIR_LOGIN_OTHER_ACCOUNT";

    /// Every code of this module.
    pub const ALL: &[&str] = &[ADDRESS_INVALID, SERVICE_FAILED, OTHER_ACCOUNT];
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
    /// Whether what `kept` has is of this run of the app, or has been looked
    /// at. Held while it is read or written.
    kept: tokio::sync::Mutex<bool>,
}

#[derive(Default)]
struct State {
    /// The servers that were found since the app started, by their names.
    found: BTreeMap<String, Arc<dyn ServerApi>>,
    human_check: Option<HumanCheck>,
    under_way: Option<Arc<OpenLogin>>,
    /// The way to Google or Apple that the user went on last, for a login or
    /// a second verification, as long as that is under way.
    visit: Weak<Visit>,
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

/// A login that is under way.
struct OpenLogin {
    server: Arc<dyn ServerApi>,
    way: Way,
    /// What the server gave for the right code or token. With that the same
    /// one gets the user in once more when something fails after it. Held
    /// while one is being tried.
    granted: tokio::sync::Mutex<Option<Granted>>,
}

enum Way {
    /// With codes to one address.
    Codes {
        to: CodeAddress,
        sent: Arc<tokio::sync::Mutex<Sent>>,
    },
    /// With an account at Google or Apple.
    Service {
        visit: Arc<Visit>,
        server_nonce: [u8; 32],
        /// How long the server takes a token for that nonce.
        until: Timestamp,
    },
}

/// What was sent to the address of a login.
#[derive(Default)]
struct Sent {
    codes: SentCodes,
    /// The invite code that the user gave for the latest.
    invite_code: Option<String>,
}

struct Granted {
    /// The code or the token.
    proof: Zeroizing<String>,
    login: LoginResult,
    until: Timestamp,
}

impl OpenLogin {
    fn new(server: Arc<dyn ServerApi>, way: Way) -> Arc<Self> {
        Arc::new(Self {
            server,
            way,
            granted: tokio::sync::Mutex::default(),
        })
    }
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
                kept: tokio::sync::Mutex::default(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn account(&self) -> &Account {
        &self.inner.account
    }

    pub(crate) fn clock(&self) -> &dyn Clock {
        &*self.inner.clock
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
        let (api, address) = (&*server, &to);
        let request = |answer| async move { api.send_code(address, &answer, invite_code).await };
        let new = self.new_code(api, to.method(), request).await?;
        let open = {
            let mut state = self.state();
            state.begin();
            match state.under_way.as_deref() {
                Some(OpenLogin {
                    server: before,
                    way: Way::Codes { to: address, sent },
                    ..
                }) if *address == to && before.address().name == server.address().name => Arc::clone(sent),
                _ => {
                    let sent = Arc::default();
                    let way = Way::Codes {
                        to,
                        sent: Arc::clone(&sent),
                    };
                    state.under_way = Some(OpenLogin::new(server, way));
                    sent
                }
            }
        };
        let sent = {
            let mut open = open.lock().await;
            open.invite_code = invite_code.map(str::to_owned);
            open.codes.add(new)
        };
        self.keep().await;
        Ok(sent)
    }

    /// Has `server` send a code for `method`: `request` asks it to, with the
    /// answer to a puzzle.
    pub(crate) async fn new_code<F>(
        &self,
        server: &dyn ServerApi,
        method: LoginMethod,
        request: impl Fn(ChallengeAnswer) -> F,
    ) -> Result<NewCode>
    where
        F: Future<Output = Result<server_api::CodeSent>>,
    {
        let asked = self.inner.clock.now();
        let sent = self.with_human_check(server, method, request).await;
        let sent = sent.map_err(|error| match error.code.as_str() {
            error_codes::M_INVALID_PARAM => address::invalid(),
            _ => error,
        })?;
        Ok(NewCode { sent, asked })
    }

    /// Logs in with a code that [`Self::send_code`] sent, or signs up.
    /// `login_guard` is the login passphrase, once the server has asked for
    /// it. Ends in [`Account::enter`], whose errors this can fail with too:
    /// called again with the same code, it goes on from there.
    pub async fn log_in_with_code(&self, code: &str, login_guard: Option<&str>) -> Result<LoginOutcome> {
        let login = self.state().under_way.clone();
        let Some((login, Way::Codes { to, sent })) = login.as_ref().map(|login| (login, &login.way)) else {
            return Err(UsirError::invalid_input("no code was sent"));
        };
        let code = address::read_code(code)?;
        let try_code = async {
            let (server, code) = (&*login.server, code.as_str());
            let ask = |session| async move { server.verify_code(&session, code, login_guard).await };
            let mut sent = sent.lock().await;
            sent.codes.try_each(self.inner.clock.now(), ask).await
        };
        self.finish(login, &identity_of(to), &code, try_code, expired).await
    }

    /// Ends `login` in [`Account::enter`]: the user has shown with `proof`, a
    /// code or a token, that they are `identity`. `ask` has the server look
    /// at that. It is left out when the server has done so before, and only
    /// what came after it failed. `used_up` is the error for a proof that the
    /// server does not take again.
    async fn finish(
        &self,
        login: &Arc<OpenLogin>,
        identity: &LoginIdentity,
        proof: &str,
        ask: impl Future<Output = Result<LoginResult>>,
        used_up: fn(&'static str) -> UsirError,
    ) -> Result<LoginOutcome> {
        let (account, address) = (&self.inner.account, login.server.address());
        account.may_enter(address, None, identity)?;

        let mut kept = login.granted.lock().await;
        let now = self.inner.clock.now();
        let known = kept.take_if(|granted| granted.proof.as_str() == proof && now < granted.until);
        let is_retry = known.is_some();
        let granted = match known {
            Some(granted) => granted.login,
            None => {
                *kept = None;
                let answer = ask.await;
                if answer.as_ref().is_err_and(is_deleted)
                    && let Some(user_id) = account.known_as(identity).await?
                {
                    account.deleted_at_server(&user_id).await?;
                }
                answer?
            }
        };
        let is_this = |other: &mut Arc<OpenLogin>| Arc::ptr_eq(other, login);
        if !self.state().under_way.as_mut().is_some_and(is_this) {
            return Err(cancelled());
        }
        match account.enter(address, &granted, identity).await {
            Ok(()) => {
                self.state().under_way.take_if(is_this);
                self.keep().await;
                Ok(match granted.new_account {
                    true => LoginOutcome::NewAccount,
                    false => LoginOutcome::ExistingAccount,
                })
            }
            Err(error) if error.code == codes::OTHER_ACCOUNT => {
                self.state().under_way.take_if(is_this);
                self.keep().await;
                Err(error)
            }
            // The first time, its answer was lost: the server had taken the
            // login token.
            Err(error) if is_retry && error.kind == ErrorKind::Forbidden => Err(used_up("the login has been used")),
            Err(error) => {
                *kept = Some(Granted {
                    proof: Zeroizing::new(proof.to_owned()),
                    until: now.saturating_add(granted.valid_for),
                    login: granted,
                });
                Err(error)
            }
        }
    }

    /// Logs out ([`Account::log_out`]). A login that is under way is given up
    /// with that: the user does not come back to it, and nothing of it stays
    /// on this phone.
    pub async fn log_out(&self, keep_messages: bool) -> Result<()> {
        self.give_up().await;
        self.account().log_out(keep_messages).await
    }
}

/// Who shows with a code to `address` that it is theirs.
fn identity_of(address: &CodeAddress) -> LoginIdentity {
    match address.clone() {
        CodeAddress::Email(address) => LoginIdentity::Email { address },
        CodeAddress::Phone(number) => LoginIdentity::Phone { number },
    }
}

/// Whether the server says that the account was deleted.
pub(crate) fn is_deleted(refusal: &UsirError) -> bool {
    refusal.code == error_codes::M_USER_DEACTIVATED
}

pub(crate) fn other_account() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::OTHER_ACCOUNT,
        "the login is for another account than the one on this phone",
    )
}

fn cancelled() -> UsirError {
    UsirError::new(
        ErrorKind::Cancelled,
        error_codes::CANCELLED,
        "another login has taken the place of this one",
    )
}
