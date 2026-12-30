// SPDX-License-Identifier: AGPL-3.0-only

//! The login that is under way, for when the app is closed before it is over.
//! On a phone with little memory the system ends the app while the user reads
//! the code in another one, or logs in to Google or Apple in the browser.
//! Without this neither the code nor the link would be of any use when they
//! come back, and the next one would not be either.
//!
//! It is in the phone's secure storage, for the address in it, and only for
//! as long as the login can go on: until it is over, another one takes its
//! place, or the app finds that no code counts any more. What gets somebody
//! into an account is never written down: neither the code nor the login
//! passphrase, nor what Google, Apple or the server have answered.
//!
//! A phone on which that fails goes on without. The user starts again then.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use usir_security::oidc_nonce;
use usir_types::secret_store::codes as secret_codes;
use usir_types::server_api::{CodeAddress, LoginMethod, LoginService, ServerAddress};
use usir_types::{SecretAccess, SecretBytes, Timestamp};

use super::sent_codes::{KeptCode, SentCodes};
use super::{CodeSent, Logins, OpenLogin, Sent, Visit, Way, identity_of};
use crate::account::LoginIdentity;

#[cfg(test)]
mod tests;

/// Its name in the secure storage.
const NAME: &str = "login";

/// The version of [`Record`]. Another one is of no use.
const VERSION: u8 = 1;

/// A login that is under way (C1 `LoginUnderWay`).
#[derive(Clone, PartialEq, Eq)]
pub enum LoginUnderWay {
    /// The user has been sent a code.
    Code {
        /// The name of the server.
        server: String,
        /// Where it went.
        to: CodeAddress,
        /// The invite code that they gave for it.
        invite_code: Option<String>,
        /// How long the latest one counts, and how long to wait for another.
        sent: CodeSent,
    },
    /// The user is logging in to Google or Apple.
    Service {
        /// The name of the server.
        server: String,
        /// Which of the two.
        service: LoginService,
        /// The page in the browser.
        url: String,
    },
}

/// What is written down.
#[derive(Serialize, Deserialize)]
struct Record {
    v: u8,
    server: ServerAddress,
    way: RecordedWay,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RecordedWay {
    Codes {
        method: LoginMethod,
        address: String,
        invite_code: Option<String>,
        codes: Vec<KeptCode>,
    },
    Service {
        service: LoginService,
        state: String,
        server_nonce: [u8; 32],
        until: Timestamp,
    },
}

impl Record {
    /// What to write down of `login`; `None` when nobody could go on with it
    /// after a restart.
    async fn of(login: &OpenLogin) -> Option<Self> {
        let way = match &login.way {
            Way::Codes { to, sent } => {
                let sent = sent.lock().await;
                RecordedWay::Codes {
                    method: to.method(),
                    address: to.as_str().to_owned(),
                    invite_code: sent.invite_code.clone(),
                    codes: sent.codes.to_keep(),
                }
            }
            // The token is not written down, and no other one counts.
            Way::Service { visit, .. } if visit.is_answered() => return None,
            Way::Service {
                visit,
                server_nonce,
                until,
            } => RecordedWay::Service {
                service: visit.service,
                state: visit.state.clone(),
                server_nonce: *server_nonce,
                until: *until,
            },
        };
        Some(Self {
            v: VERSION,
            server: login.server.address().clone(),
            way,
        })
    }
}

impl Logins {
    /// The login that is under way, also the one from before the app was
    /// closed, for as long as it can go on: a code still counts, and there is
    /// no other account on this phone.
    pub async fn under_way(&self) -> Option<LoginUnderWay> {
        self.take_up().await;
        let login = self.state().under_way.clone()?;
        let server = login.server.address().name.clone();
        let now = self.clock().now();
        match &login.way {
            Way::Codes { to, sent } => {
                let open = sent.lock().await;
                Some(LoginUnderWay::Code {
                    server,
                    to: to.clone(),
                    invite_code: open.invite_code.clone(),
                    sent: open.codes.latest(now)?,
                })
            }
            Way::Service {
                visit,
                server_nonce,
                until,
            } => {
                let nonce = oidc_nonce::login_nonce(server_nonce, &server)?;
                (now < *until).then(|| LoginUnderWay::Service {
                    server,
                    service: visit.service,
                    url: visit.page(&nonce),
                })
            }
        }
    }

    /// Goes on with the login that was under way when the app was closed,
    /// unless there has been another one since.
    pub(super) async fn take_up(&self) {
        let mut is_known = self.inner.kept.lock().await;
        if *is_known {
            return;
        }
        let secrets = self.account().secrets();
        let record = match secrets.get(NAME).await {
            Ok(None) => {
                *is_known = true;
                return;
            }
            Ok(Some(record)) => self.read(&record),
            Err(error) if error.code == secret_codes::LOST => None,
            // It may be there the next time that somebody asks.
            Err(_) => return,
        };
        *is_known = true;
        let Some(login) = record else {
            let _ = secrets.delete(NAME).await;
            return;
        };
        let mut state = self.state();
        if state.under_way.is_none() {
            if let Way::Service { visit, .. } = &login.way {
                state.visit = Arc::downgrade(visit);
            }
            let name = login.server.address().name.clone();
            state.found.entry(name).or_insert_with(|| Arc::clone(&login.server));
            state.under_way = Some(login);
        }
    }

    /// The login in `record`, if it can go on.
    fn read(&self, record: &SecretBytes) -> Option<Arc<OpenLogin>> {
        let record: Record = serde_json::from_slice(record.expose()).ok()?;
        if record.v != VERSION {
            return None;
        }
        let now = self.clock().now();
        let (way, identity) = match record.way {
            RecordedWay::Codes {
                method,
                address,
                invite_code,
                codes,
            } => {
                let to = match method {
                    LoginMethod::Email => CodeAddress::Email(address),
                    LoginMethod::Phone => CodeAddress::Phone(address),
                    _ => return None,
                };
                let codes = SentCodes::from_kept(method, codes);
                codes.latest(now)?;
                let identity = identity_of(&to);
                let sent = Arc::new(tokio::sync::Mutex::new(Sent { codes, invite_code }));
                (Way::Codes { to, sent }, identity)
            }
            RecordedWay::Service { until, .. } if until <= now => return None,
            RecordedWay::Service {
                service,
                state,
                server_nonce,
                until,
            } => {
                let identity = match service {
                    LoginService::Google => LoginIdentity::Google { email: None },
                    LoginService::Apple => LoginIdentity::Apple { email: None },
                };
                let way = Way::Service {
                    visit: Arc::new(Visit::new(service, state)),
                    server_nonce,
                    until,
                };
                (way, identity)
            }
        };
        // The user can have got in another way meanwhile.
        self.account().may_enter(&record.server, None, &identity).ok()?;
        let server = self.inner.servers.open(&record.server, None);
        Some(OpenLogin::new(server, way))
    }

    /// The user does not want to go on with the login that is under way.
    pub(super) async fn give_up(&self) {
        self.state().under_way = None;
        self.keep().await;
    }

    /// Writes down which login is under way now, or that none is.
    pub(super) async fn keep(&self) {
        let mut is_known = self.inner.kept.lock().await;
        *is_known = true;
        // An answer that comes now is not for the app that is open instead.
        if !self.account().is_open() {
            return;
        }
        let login = self.state().under_way.clone();
        let record = match &login {
            Some(login) => Record::of(login).await,
            None => None,
        };
        let secrets = self.account().secrets();
        if let Some(record) = record {
            let record = SecretBytes::new(serde_json::to_vec(&record).expect("JSON"));
            let access = SecretAccess::WhileUnlocked;
            if secrets.put_with_access(NAME, record, access).await.is_ok() {
                return;
            }
        }
        // Better none than the one before.
        let _ = secrets.delete(NAME).await;
    }
}
