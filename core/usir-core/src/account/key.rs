// SPDX-License-Identifier: AGPL-3.0-only

//! The key of a key identity on this phone (WP4). Whoever has it has the
//! account, so this says when it comes and when it goes. It is in the phone's
//! secure storage and nowhere else, and all that `account.json` has of it is
//! what is still to be deleted.
//!
//! On a phone without an account a key can *wait*. As a rule this phone has
//! made it, and the account is not registered yet. It can also be the key of
//! an account that the server has: the app was stopped in the middle of the
//! login, or another phone kept the account in the end. A server takes no key
//! away, since for all this phone knows it is the only one.

use std::sync::Arc;

use usir_security::stored_key::{self, StoredKey};
use usir_types::identity::{MnemonicLanguage, codes as identity_codes};
use usir_types::server_api::{LoginResult, ServerAddress};
use usir_types::{ErrorKind, Result, UserId, UsirError};

use super::enter::Pass;
use super::file::AccountFile;
use super::{Account, Inner, Known, LoginIdentity, Phase, Reason, State, is_key_identity};

#[cfg(test)]
mod tests;

impl Account {
    /// Makes a key for a new account on the server called `server_name`,
    /// whose words the user is shown in `language`. It waits on this phone
    /// until it is registered or dropped.
    ///
    /// Fails with `InvalidInput` when there is an account on this phone, or
    /// `server_name` is no server name in lower case, and as
    /// [`StoredKey::is_here`] when a key waits already.
    pub async fn create_key(&self, server_name: &str, language: MnemonicLanguage) -> Result<StoredKey> {
        let inner = Arc::clone(&self.inner);
        self.run(inner.create_key(server_name.to_owned(), language)).await?
    }

    /// The key that waits on this phone, if there is one. Fails as
    /// [`StoredKey::read`].
    pub async fn waiting_key(&self) -> Result<Option<StoredKey>> {
        let inner = Arc::clone(&self.inner);
        self.run(async move { inner.waiting_key(&mut *inner.file.lock().await).await })
            .await?
    }

    /// The user has shown that they have a backup of the key of `user_id`.
    /// Fails with `NotFound` when that is not the one that waits.
    pub async fn key_is_backed_up(&self, user_id: &UserId) -> Result<()> {
        self.run(Arc::clone(&self.inner).key_is_backed_up(user_id.clone()))
            .await?
    }

    /// Drops the key that waits on this phone, or one that nobody can read
    /// (C1 `AuthApi::discard_key_identity`, which names the errors).
    pub async fn discard_key(&self) -> Result<()> {
        self.run(Arc::clone(&self.inner).discard_key()).await?
    }

    /// The key of the account here, if the user can log in again with it and
    /// needs no backup: C1 `AuthApi::log_in_again_with_key` says when. Fails
    /// as [`StoredKey::read`].
    pub async fn key_to_log_in_again(&self) -> Result<Option<StoredKey>> {
        let State { account, reason, .. } = self.state();
        match reason {
            Some(Reason::LogInAgain | Reason::ArchiveKeyMissing | Reason::ArchiveDamaged) => {}
            _ => return Ok(None),
        }
        let key = StoredKey::read(&*self.inner.secrets).await?;
        Ok(key.filter(|key| account.is_none_or(|known| known.user_id == *key.user_id())))
    }

    /// The key that is about to replace the one of [`Self::key_to_log_in_again`],
    /// once the server may have it. It logs in when that has taken it, and the
    /// answer got lost. `None` when there is none, or nobody can read it any
    /// more. Fails as [`StoredKey::read`] otherwise.
    pub(crate) async fn submitted_key(&self) -> Result<Option<StoredKey>> {
        match StoredKey::read_submitted(&*self.inner.secrets).await {
            Err(e) if e.code == identity_codes::KEY_IDENTITY_UNREADABLE => Ok(None),
            key => key,
        }
    }

    /// `key` as [`StoredKey::as_known_here`] has it. A key that waits, or that
    /// nobody can read, is for [`Self::may_enter_with_key`] to tell.
    pub(crate) async fn as_known_here(&self, key: StoredKey) -> Result<StoredKey> {
        key.as_known_here(&*self.inner.secrets).await
    }

    /// Whether the key identity `user_id` can log in here at all: there is no
    /// account on this phone, or nothing is left of it but its messages or an
    /// archive that nobody can open. [`Self::may_enter_with_key`] says more,
    /// once the key and the address of its server are there.
    pub fn is_open_to_key_of(&self, user_id: &UserId) -> bool {
        let server_name = user_id.server_name().unwrap_or_default();
        self.state()
            .may_enter(server_name, Some(user_id), &LoginIdentity::Key)
            .is_ok()
    }

    /// Whether [`Self::enter_with_key`] is open to `key`, which the user has
    /// brought along, as far as that can be told before the login. Fails as
    /// [`Self::may_enter`]; and with `KEY_IDENTITY_EXISTS` as long as a key
    /// that is not registered waits, be it this one: the user has to finish
    /// that first.
    ///
    /// The words of a key that has replaced another one do not tell the
    /// account. It may be the one here, and only the server can say.
    pub async fn may_enter_with_key(&self, server: &ServerAddress, key: &StoredKey) -> Result<()> {
        let account = self.state().account;
        let may_be_here = |user_id: &UserId| may_be_of(key, user_id);
        let user_id = match account.is_some_and(|known| may_be_here(&known.user_id)) {
            true => None,
            false => Some(key.user_id()),
        };
        self.may_enter(server, user_id, &LoginIdentity::Key)?;
        if self.waiting_key().await?.is_some_and(|waiting| waiting.is_new()) {
            return Err(stored_key::key_identity_exists());
        }
        let secrets = &*self.inner.secrets;
        match stored_key::account(secrets)
            .await?
            .is_some_and(|here| may_be_here(&here))
        {
            true => Ok(()),
            false => key.is_here(secrets).await.map(|_| ()),
        }
    }

    /// Logs in as [`Self::enter`] does, to the key identity of `key`, which
    /// from then on is on this phone. When that fails, a key that was not
    /// here before does not stay.
    ///
    /// `granted` may be for another account than `key` says, whose words do
    /// not tell when it has replaced another key. This phone keeps the key
    /// once the account itself has shown that it goes with it, and otherwise
    /// logs out again: fails as [`StoredKey::of_account`] then.
    pub async fn enter_with_key(&self, server: &ServerAddress, granted: &LoginResult, key: StoredKey) -> Result<()> {
        let pass = Pass {
            granted: granted.clone(),
            identity: LoginIdentity::Key,
            key: Some(key),
        };
        self.run(Arc::clone(&self.inner).enter(server.clone(), pass)).await?
    }
}

/// Whether `key` may be one of the key identity `user_id`, although it says
/// that it is another account: it is known by its words, and they do not tell
/// whether it has replaced another key.
fn may_be_of(key: &StoredKey, user_id: &UserId) -> bool {
    !key.is_rotated() && is_key_identity(user_id) && user_id.server_name() == Some(key.server_name())
}

impl Inner {
    async fn create_key(self: Arc<Self>, server_name: String, language: MnemonicLanguage) -> Result<StoredKey> {
        let mut held = self.file.lock().await;
        if self.state.borrow().phase != Phase::SignedOut {
            return Err(UsirError::invalid_input("there is an account on this phone"));
        }
        let key = StoredKey::generate(&server_name, language, &*self.rng)?;
        // What an earlier logout has left to delete must not be this one.
        self.forget_key(&mut held).await?;
        key.store(&*self.secrets).await?;
        Ok(key)
    }

    async fn waiting_key(&self, held: &mut Option<AccountFile>) -> Result<Option<StoredKey>> {
        if self.state.borrow().phase != Phase::SignedOut {
            return Ok(None);
        }
        // One that is still to be deleted does not wait.
        self.forget_key(held).await?;
        StoredKey::read(&*self.secrets).await
    }

    async fn key_is_backed_up(self: Arc<Self>, user_id: UserId) -> Result<()> {
        let mut held = self.file.lock().await;
        let waiting = self.waiting_key(&mut held).await?;
        let waiting = waiting.filter(|key| *key.user_id() == user_id);
        let mut key = waiting.ok_or_else(|| UsirError::not_found("that key does not wait on this phone"))?;
        key.set_backed_up();
        key.store(&*self.secrets).await
    }

    async fn discard_key(self: Arc<Self>) -> Result<()> {
        let _held = self.file.lock().await;
        let now = self.state.borrow().clone();
        let is_in_use = match StoredKey::read(&*self.secrets).await {
            Ok(None) => return Ok(()),
            // When nobody can tell whose account is here, it may be this one's.
            Ok(Some(key)) => match &now.account {
                Some(known) => known.user_id == *key.user_id(),
                None => now.phase == Phase::ArchiveUnavailable,
            },
            // What is logged in goes on without it, until the next start.
            Err(e) if e.code == identity_codes::KEY_IDENTITY_UNREADABLE => {
                now.login.is_some() && now.account.as_ref().is_some_and(Known::is_key_identity)
            }
            Err(e) => return Err(e),
        };
        if is_in_use {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                identity_codes::KEY_IDENTITY_IN_USE,
                "it is the key of the account on this phone",
            ));
        }
        stored_key::delete(&*self.secrets, None).await
    }
}
