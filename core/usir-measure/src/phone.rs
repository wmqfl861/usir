// SPDX-License-Identifier: AGPL-3.0-only

//! What the tests that need a server do on the phone: the account that is made
//! for them, and what of the test of the notices ([`crate::notices`]) is here
//! while it goes on.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io};

use async_trait::async_trait;
use serde_json::{Value, json};
use usir_core::account::{Account, KeptLogin, kept_login};
use usir_core::login::Logins;
use usir_core::online::Connection;
use usir_core::{Online, OsRng};
use usir_matrix::Requests;
use usir_security::stored_key::StoredKey;
use usir_types::clock::timeout;
use usir_types::error::codes::M_FORBIDDEN;
use usir_types::identity::MnemonicLanguage;
use usir_types::server_api::{KeyLogin, LoginMethod};
use usir_types::{Clock, ErrorKind, Result, SecretStore, UserId, UsirError};

use crate::Measurement;
use crate::notices::{self, Homeserver, Method, Plan, Way};

/// The error codes of this module.
pub mod codes {
    /// Somebody uses the app: its account was not made for a test.
    pub const ACCOUNT_IN_USE: &str = "USIR_DIAGNOSTICS_ACCOUNT_IN_USE";
    /// The server sends messages at once or not at all.
    pub const NOTHING_LATER: &str = "USIR_DIAGNOSTICS_NOTHING_LATER";
}

/// The directory of the tests in that of the app's data.
const DIR: &str = "test_account";

/// The ID of the account that was made for the tests. This touches no other:
/// the app can have been in use before the tester got the measuring one.
const ACCOUNT: &str = "account";

/// The [`Plan`], from when all of it is with the server.
const PLAN: &str = "plan.json";

/// While this is there, native code adds a line for every message that the
/// phone hears of (`Arrival.kt`): the ID of the message and the time, in
/// milliseconds since the epoch. No other app than the measuring one makes it.
const ARRIVED: &str = "arrived";

/// How long the first sync of a new account may take.
const FIRST_SYNC: Duration = Duration::from_secs(60);

/// So many messages for later does Synapse keep for one account.
const MOST_MESSAGES: u32 = 100;

/// Nobody writes the words down.
const LANGUAGE: MnemonicLanguage = MnemonicLanguage::English;

/// How far the test of the notices is.
#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    /// There is none.
    None,
    /// The account for the tests is logged in.
    Prepared,
    /// The server has the messages, and nobody has ended it yet.
    Started(Plan),
}

/// The phone that is tested: the parts of the app that the tests use.
pub struct Phone<'a> {
    /// Where the app keeps its data.
    pub data_dir: &'a Path,
    /// The app's account, which the tests may only touch when they made it.
    pub account: &'a Account,
    /// How the app logs in.
    pub logins: &'a Logins,
    /// What works for the account once it is logged in.
    pub online: &'a Online,
    /// Where the token of the login is.
    pub secrets: &'a Arc<dyn SecretStore>,
    /// The time.
    pub clock: &'a dyn Clock,
}

impl Phone<'_> {
    /// The account that was made for the tests, while it is logged in.
    pub fn user(&self) -> Option<UserId> {
        let is_here = self.account.state().login.is_some() && self.has_its_account();
        self.its_account().filter(|_| is_here)
    }

    /// Logs in to an account made for the tests on `server`, unless that has
    /// happened. Fails with [`codes::ACCOUNT_IN_USE`] when somebody uses the
    /// app.
    pub async fn prepare(&self, server: &str, invite_code: Option<&str>) -> Result<()> {
        let state = self.account.state();
        if state.account.is_some() {
            if !self.has_its_account() {
                return Err(in_use());
            }
            if state.login.is_some() {
                return self.set_up_identity().await;
            }
            // The server has ended the login, and with it the tests before.
            self.end().await?;
        }
        let key = match self.account.waiting_key().await? {
            Some(key) if self.its_account().as_ref() != Some(key.user_id()) => return Err(in_use()),
            // The answer got lost the last time.
            Some(key) if key.server_name() == server => key,
            other => {
                if other.is_some() {
                    self.account.discard_key().await?;
                }
                self.account.create_key(server, LANGUAGE).await?
            }
        };
        let dir = self.dir();
        fs::create_dir_all(&dir)
            .and_then(|()| fs::write(dir.join(ACCOUNT), key.user_id().as_str()))
            .map_err(|e| storage(&e))?;
        // Nobody needs this account after the tests.
        self.account.key_is_backed_up(key.user_id()).await?;
        self.logins.register_key(invite_code).await?;
        self.set_up_identity().await
    }

    /// Makes the account's encryption identity, unless there is one: nobody
    /// sends anything to a phone that no identity vouches for. The app does
    /// that on its own, but tries again only after a while, and the tester
    /// waits to hear whether it worked.
    async fn set_up_identity(&self) -> Result<()> {
        let mut connection = self.online.connection();
        // What the account has comes with the first sync.
        let synced = connection.wait_for(|now| *now == Connection::Connected);
        let synced = timeout(self.clock, FIRST_SYNC, synced).await?;
        synced.map_err(|_| UsirError::closed("the app is closing"))?;
        self.online
            .with(|modules| async move { modules.identity.set_up().await })
            .await
            .map(drop)
    }

    /// Ends the tests: the account logs out, and nothing stays on the phone.
    pub async fn end(&self) -> Result<()> {
        if self.has_its_account() {
            self.account.log_out(false).await?;
        }
        match fs::remove_dir_all(self.dir()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(storage(&e)),
            _ => Ok(()),
        }
    }

    /// How far the test of the notices is.
    pub fn notices(&self) -> Progress {
        match self.under_way() {
            Some(plan) => Progress::Started(plan),
            None if self.user().is_some() => Progress::Prepared,
            None => Progress::None,
        }
    }

    /// Has the server send `messages` messages over `time`
    /// ([`notices::plan`]), at most [`MOST_MESSAGES`]. Fails with
    /// [`codes::NOTHING_LATER`] when it does not do so.
    pub async fn start_notices(
        &self,
        way: Way,
        messages: u32,
        time: Duration,
        invite_code: Option<&str>,
    ) -> Result<()> {
        if !self.has_its_account() {
            return Err(UsirError::no_session());
        }
        if messages > MOST_MESSAGES {
            return Err(UsirError::invalid_input("more messages than a server keeps"));
        }
        let mine = self.login().await?;
        let receiver = Server::of(&mine)?;
        let sender = self.another_account(&mine.account.server.name, invite_code).await?;
        let dir = self.dir();
        // From a test before this one.
        match fs::remove_file(dir.join(PLAN)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(storage(&e)),
            _ => fs::write(dir.join(ARRIVED), "").map_err(|e| storage(&e))?,
        }
        let user = &mine.account.user_id;
        let plan = notices::plan(&sender, &receiver, user, way, messages, time, self.clock, &OsRng)
            .await
            .map_err(|error| match error.code.as_str() {
                M_FORBIDDEN => UsirError::new(
                    ErrorKind::Unsupported,
                    codes::NOTHING_LATER,
                    "the server does not send messages at a later time",
                ),
                _ => error,
            })?;
        let plan = serde_json::to_string(&plan).map_err(|_| UsirError::internal("write the plan"))?;
        fs::write(dir.join(PLAN), plan).map_err(|e| storage(&e))
    }

    /// What has come of it until now ([`notices::measure`]).
    pub async fn measure_notices(&self) -> Result<Vec<Measurement>> {
        let plan = self
            .under_way()
            .ok_or_else(|| UsirError::not_found("no test of the notices is under way"))?;
        let receiver = Server::of(&self.login().await?)?;
        let arrived = fs::read_to_string(self.dir().join(ARRIVED)).map_err(|e| storage(&e))?;
        notices::measure(&receiver, &plan, &arrived, self.clock).await
    }

    fn under_way(&self) -> Option<Plan> {
        let plan = fs::read(self.dir().join(PLAN)).ok()?;
        serde_json::from_slice(&plan).ok()
    }

    /// The account that was made for the tests, whether or not it is here.
    fn its_account(&self) -> Option<UserId> {
        let user = fs::read_to_string(self.dir().join(ACCOUNT)).ok()?;
        Some(user.into())
    }

    /// Whether the account on this phone is the one that was made for them.
    fn has_its_account(&self) -> bool {
        let here = self.account.state().account.map(|account| account.user_id);
        here.is_some() && here == self.its_account()
    }

    /// A new account on the same server, to send from. Nobody can log in to it
    /// again: its key is gone when this returns.
    async fn another_account(&self, server: &str, invite_code: Option<&str>) -> Result<Server> {
        let server = self.logins.server(server).await?;
        let (server, clock) = (&*server, self.clock);
        let address = server.address();
        let key = &StoredKey::generate(&address.name, LANGUAGE, &OsRng)?;
        let sign_up = |answer| async move {
            let challenge = server.key_challenge(None).await?.challenge;
            let login = KeyLogin {
                public_key: key.public_key(),
                user_id: None,
                signature: key.sign_login(&challenge, clock.now())?,
                login_only: false,
                answer: Some(answer),
                invite_code: invite_code.map(str::to_owned),
            };
            server.verify_key(&login).await
        };
        let granted = self.logins.with_human_check(server, LoginMethod::Key, sign_up).await?;
        let login = json!({
            "type": "m.login.token",
            "token": granted.login_token,
            "device_id": granted.device_id,
        });
        let login = Requests::new(&address.url, None)?.post(&["login"], &[], &login).await?;
        let token = login["access_token"].as_str();
        let token = token.ok_or_else(|| UsirError::internal("log in: the server gave no token"))?;
        Ok(Server(Requests::new(&address.url, Some(token))?))
    }

    async fn login(&self) -> Result<KeptLogin> {
        kept_login(self.data_dir, self.secrets)
            .await?
            .ok_or_else(UsirError::no_session)
    }

    fn dir(&self) -> PathBuf {
        self.data_dir.join(DIR)
    }
}

fn in_use() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::ACCOUNT_IN_USE,
        "the account in this app was not made for a test",
    )
}

fn storage(error: &io::Error) -> UsirError {
    UsirError::internal(format!("the tests on the phone: {}", error.kind()))
}

struct Server(Requests);

impl Server {
    fn of(login: &KeptLogin) -> Result<Self> {
        Ok(Self(Requests::new(
            &login.account.server.url,
            Some(&login.session.access_token),
        )?))
    }
}

#[async_trait]
impl Homeserver for Server {
    async fn ask(&self, method: Method, path: &[&str], query: &[(&str, &str)]) -> Result<Value> {
        match method {
            Method::Get => self.0.get(path, query).await,
            Method::Post(body) => self.0.post(path, query, &body).await,
            Method::Put(body) => self.0.put(path, query, &body).await,
        }
    }
}
