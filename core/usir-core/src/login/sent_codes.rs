// SPDX-License-Identifier: AGPL-3.0-only

//! The codes that a server has sent to one address, for a login or for a
//! second verification. The user can give any of them that still counts:
//! they may arrive late, and in another order.

use serde::{Deserialize, Serialize};
use usir_types::error_codes::{
    USIR_AUTH_CODE_EXPIRED, USIR_AUTH_CODE_INVALID, USIR_AUTH_LOGIN_GUARD_INVALID, USIR_AUTH_LOGIN_GUARD_REQUIRED,
};
use usir_types::server_api::{self, CodeSession, LoginMethod};
use usir_types::{ErrorKind, Result, Timestamp, UsirError};

use super::CodeSent;

/// A code that a server has just sent.
pub(crate) struct NewCode {
    pub(super) sent: server_api::CodeSent,
    /// When this phone asked for it, or a little earlier.
    pub(super) asked: Timestamp,
}

/// See the module documentation.
#[derive(Default)]
pub(crate) struct SentCodes {
    /// Those that are not over, the latest at the end.
    open: Vec<SentCode>,
}

struct SentCode {
    session: CodeSession,
    until: Timestamp,
    /// When the next one can go.
    next: Timestamp,
    /// The user has given this one, and the server asks for the login
    /// passphrase as well.
    is_right: bool,
}

/// A code as it is written down (`kept`).
#[derive(Serialize, Deserialize)]
pub(super) struct KeptCode {
    session: String,
    until: Timestamp,
    next: Timestamp,
}

impl SentCodes {
    /// Those that were written down, which came by `method`.
    pub(super) fn from_kept(method: LoginMethod, kept: Vec<KeptCode>) -> Self {
        let open = kept.into_iter().map(|code| SentCode {
            session: CodeSession {
                method,
                id: code.session,
            },
            until: code.until,
            next: code.next,
            is_right: false,
        });
        Self { open: open.collect() }
    }

    /// What to write down of them.
    pub(super) fn to_keep(&self) -> Vec<KeptCode> {
        let open = self.open.iter().map(|sent| KeptCode {
            session: sent.session.id.clone(),
            until: sent.until,
            next: sent.next,
        });
        open.collect()
    }

    /// What there is to tell the user about the latest one at `now`; `None`
    /// when none counts any more.
    pub(super) fn latest(&self, now: Timestamp) -> Option<CodeSent> {
        let latest = self.open.iter().rfind(|sent| now < sent.until)?;
        Some(CodeSent {
            valid_for: latest.until.saturating_duration_since(now),
            resend_after: latest.next.saturating_duration_since(now),
        })
    }

    /// Another one is on its way. Gives what to tell the user about it.
    pub(crate) fn add(&mut self, NewCode { sent, asked }: NewCode) -> CodeSent {
        self.open.push(SentCode {
            session: sent.session,
            until: asked.saturating_add(sent.valid_for),
            next: asked.saturating_add(sent.resend_after),
            is_right: false,
        });
        CodeSent {
            valid_for: sent.valid_for,
            resend_after: sent.resend_after,
        }
    }

    /// The user has given a code: `ask` asks the server whether it is the one
    /// of that session. What the server gives for the right one is given
    /// here, and that one is over.
    pub(crate) async fn try_each<T, F>(&mut self, now: Timestamp, ask: impl Fn(CodeSession) -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        self.open.retain(|sent| now < sent.until);
        let mut refused = expired("no code counts any more");
        // The one that is known to be right first, then from the latest on.
        let mut order: Vec<_> = self.open.iter().map(|sent| sent.session.clone()).rev().collect();
        if let Some(right) = self.open.iter().find(|sent| sent.is_right) {
            order.retain(|session| *session != right.session);
            order.insert(0, right.session.clone());
        }
        for session in order {
            let error = match ask(session.clone()).await {
                Ok(given) => {
                    self.open.retain(|sent| sent.session != session);
                    return Ok(given);
                }
                Err(error) => error,
            };
            match error.code.as_str() {
                USIR_AUTH_CODE_EXPIRED => self.open.retain(|sent| sent.session != session),
                USIR_AUTH_CODE_INVALID => {
                    // The user has as many tries as the code with the most.
                    if refused.code == USIR_AUTH_CODE_EXPIRED || tries_left(&error) > tries_left(&refused) {
                        refused = error;
                    }
                }
                USIR_AUTH_LOGIN_GUARD_REQUIRED | USIR_AUTH_LOGIN_GUARD_INVALID => {
                    for sent in &mut self.open {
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

/// The user needs another code.
pub(crate) fn expired(why: &'static str) -> UsirError {
    UsirError::new(ErrorKind::InvalidInput, USIR_AUTH_CODE_EXPIRED, why)
}

fn tries_left(error: &UsirError) -> Option<i64> {
    error.params.as_ref().and_then(|params| params.attempts_left)
}
