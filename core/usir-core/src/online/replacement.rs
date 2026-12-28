// SPDX-License-Identifier: AGPL-3.0-only

//! Replacing the key of the key identity that is logged in, which the user does
//! when somebody else may have it (C1 `SecurityApi::prepare_key_replacement` to
//! `replace_key`). A new key waits on this phone while they make a backup of
//! it. Once they have put it in place and the server has been told, this phone
//! goes on by itself (`set_up.rs`), whether they wait for it or not.

use std::sync::Arc;

use async_trait::async_trait;
use usir_security::provider::{Replacement, Stages};
use usir_security::stored_key::StoredKey;
use usir_types::Result;
use usir_types::identity::MnemonicLanguage;

use super::Online;
use super::present::Calls;
use crate::key_backup::{KeyBackup, NewKeyPlace};

/// What puts a new key in place ([`Online::replace_key`]). It does not hold on
/// to the app.
pub struct KeyReplacing(Calls);

impl Online {
    /// Makes a new key for the account, which waits on this phone until
    /// [`Self::replace_key`] or [`Self::discard_new_key`]
    /// ([`DeviceIdentity::prepare_replacement`]). Fails as that does, and as
    /// [`Self::with`].
    ///
    /// [`DeviceIdentity::prepare_replacement`]: usir_security::provider::DeviceIdentity::prepare_replacement
    pub async fn prepare_key_replacement(&self, language: MnemonicLanguage) -> Result<StoredKey> {
        self.with(|modules| async move {
            let key = modules.identity.prepare_replacement(language).await;
            modules.security.look().await;
            key
        })
        .await
    }

    /// The new key that waits. `None` when none does, or when the server may
    /// have it already. Fails as [`StoredKey::read`] and [`Self::with`].
    pub async fn new_key(&self) -> Result<Option<StoredKey>> {
        self.calls().waiting().await
    }

    /// The backup of the new key that waits, with the same questions for as
    /// long as the app is open.
    pub fn new_key_backup(&self) -> &KeyBackup {
        self.new_key_backup
            .get_or_init(|| KeyBackup::new(Arc::new(self.calls()), self.clock.clone(), self.rng.clone()))
    }

    /// Drops the new key that waits ([`DeviceIdentity::discard_next_key`]).
    /// Fails as that does, and as [`Self::with`].
    ///
    /// [`DeviceIdentity::discard_next_key`]: usir_security::provider::DeviceIdentity::discard_next_key
    pub async fn discard_new_key(&self) -> Result<()> {
        self.with(|modules| async move {
            let done = modules.identity.discard_next_key().await;
            modules.security.look().await;
            done
        })
        .await
    }

    /// Puts the new key in place, or goes on with that after it stopped, once
    /// [`KeyReplacing::run`] is called. Fails as
    /// [`DeviceIdentity::may_replace_key`] and [`Self::with`].
    ///
    /// [`DeviceIdentity::may_replace_key`]: usir_security::provider::DeviceIdentity::may_replace_key
    pub async fn replace_key(&self) -> Result<KeyReplacing> {
        self.with(|modules| async move { modules.identity.may_replace_key().await })
            .await?;
        Ok(KeyReplacing(self.calls()))
    }
}

impl KeyReplacing {
    /// Does it ([`DeviceIdentity::replace_key`]), and tells `stages` how far it
    /// is. Can be dropped halfway: once the server may have the key, this phone
    /// goes on by itself. Fails as that does, and as [`Online::with`].
    ///
    /// [`DeviceIdentity::replace_key`]: usir_security::provider::DeviceIdentity::replace_key
    pub async fn run(self, stages: Stages<'_>) -> Result<()> {
        let replaced = self.0.with(|modules| async move {
            let _at_keys = modules.user_is_at_keys();
            let stages = |stage| {
                stages(stage);
                modules.security.look_soon();
            };
            let done = modules.identity.replace_key(&*modules.login.server, &stages).await;
            modules.security.look().await;
            done
        });
        replaced.await.map(drop)
    }
}

/// That of a key which is about to replace the present one of the account, until
/// the server may have it. Everything fails as [`Online::with`], too.
#[async_trait]
impl NewKeyPlace for Calls {
    async fn waiting(&self) -> Result<Option<StoredKey>> {
        let key = self.clone().with(|modules| async move {
            match modules.identity.replacement().await? {
                Replacement::Prepared { .. } => modules.identity.next_key().await,
                Replacement::None | Replacement::UnderWay => Ok(None),
            }
        });
        key.await
    }

    async fn is_backed_up(&self, key: &StoredKey) -> Result<()> {
        let key = key.public_key();
        let done = self.clone().with(|modules| async move {
            modules.identity.next_key_is_backed_up(&key).await?;
            modules.security.look().await;
            Ok(())
        });
        done.await
    }
}
