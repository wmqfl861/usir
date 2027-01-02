// SPDX-License-Identifier: AGPL-3.0-only

//! How the app lets go of the account while its process goes on
//! ([`Account::close`]).

use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::MutexGuard;
use usir_store::SqlArchive;
use usir_types::clock::timeout;
use usir_types::{MatrixGateway, Result, UsirError};

use super::file::AccountFile;
use super::{Account, Inner, Login};
use crate::disk::blocking;

/// How long a server has for its answer in the middle of a change: a login
/// that is nearly through gets in.
const LAST_ANSWERS: Duration = Duration::from_secs(5);

/// How long whoever uses the login or the archive has to let go of them when
/// the app closes, and how long until [`Inner::let_go`] looks again.
const LETS_GO: Duration = Duration::from_secs(2);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How far the app is with closing.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Closing {
    #[default]
    No,
    /// No change begins any more.
    Soon,
    /// Those that have begun do not wait for a server any longer.
    Now,
}

impl Inner {
    /// Has the account to itself, for a change. Fails once the app closes.
    pub(super) async fn hold(&self) -> Result<MutexGuard<'_, Option<AccountFile>>> {
        let held = self.file.lock().await;
        match *self.closing.borrow() {
            Closing::No => Ok(held),
            Closing::Soon | Closing::Now => Err(UsirError::closed("the app is closing")),
        }
    }

    /// What a server answers to `request` in the middle of a change. When the
    /// app closes meanwhile, that is as if there were no answer.
    pub(super) async fn answer<T>(&self, request: impl Future<Output = Result<T>>) -> Result<T> {
        let answer = self.unless_closing(request).await;
        answer.unwrap_or_else(|| Err(UsirError::network("the app is closing")))
    }

    /// Waits until nobody uses `login` any more, for `limit` at most, and
    /// closes `archive`, for everybody. The state has neither of them any
    /// longer.
    pub(super) async fn let_go(&self, archive: Option<Arc<SqlArchive>>, login: Option<Login>, limit: Duration) {
        if let Some(login) = login {
            *self.let_go_of() = Some(Arc::downgrade(&login.device.matrix));
        }
        let is_let_go = async {
            while !self.is_let_go() {
                self.clock.sleep(LOOK_AGAIN).await;
            }
        };
        let _ = timeout(&*self.clock, limit, is_let_go).await;
        if let Some(archive) = archive {
            let closed = blocking("close the archive", move || {
                archive.close();
                Ok(())
            });
            let _ = closed.await;
        }
    }

    /// Whether nobody has the login any more that [`Self::let_go`] was for.
    /// Two of them with the same keys would encrypt different messages with
    /// one key.
    pub(super) fn is_let_go(&self) -> bool {
        let client = self.let_go_of();
        client.as_ref().is_none_or(|client| client.strong_count() == 0)
    }

    fn let_go_of(&self) -> std::sync::MutexGuard<'_, Option<Weak<dyn MatrixGateway>>> {
        self.let_go_of.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for `what`, but not once the app closes.
    pub(super) async fn unless_closing<T>(&self, what: impl Future<Output = T>) -> Option<T> {
        let mut closing = self.closing.subscribe();
        tokio::select! {
            biased;
            done = what => Some(done),
            _ = closing.wait_for(|closing| *closing == Closing::Now) => None,
        }
    }
}

impl Account {
    /// Lets go of everything on this phone, although others still have the
    /// account, so that it can be opened anew in this process: when the pages
    /// of an app are gone, what they had asked for can still wait for a
    /// network. Nothing may use the login any more
    /// ([`Online::close`](crate::Online::close)).
    ///
    /// A change that has begun comes to its end first, for which a server has
    /// some seconds. Every other one fails with `USIR_CLIENT_CLOSED` from now
    /// on, as does whatever somebody still does with the archive.
    pub async fn close(&self) {
        let inner = &self.inner;
        inner.closing.send_replace(Closing::Soon);
        let held = timeout(&*inner.clock, LAST_ANSWERS, inner.file.lock()).await;
        inner.closing.send_replace(Closing::Now);
        let held = match held {
            Ok(held) => held,
            Err(_) => inner.file.lock().await,
        };
        let mut now = self.state();
        let (archive, login) = (now.archive.take(), now.login.take());
        now.new_phone = None;
        inner.state.send_replace(now);
        drop(held);
        // Nobody uses the login any more, but for requests that need no keys.
        inner.let_go(archive, login, LETS_GO).await;
    }

    /// Whether the app is not closing.
    pub(crate) fn is_open(&self) -> bool {
        *self.inner.closing.borrow() == Closing::No
    }
}
