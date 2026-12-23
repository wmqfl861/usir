// SPDX-License-Identifier: AGPL-3.0-only

//! The key of a key identity in the phone's secure storage, for whoever has
//! no device to ask with ([`crate::provider`]): before a login, and after
//! it.

use usir_types::{Result, SecretStore, UserId};

use crate::own::{OwnKey, SECRET_NAME};

/// Whose key is on this phone. Fails with
/// `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` and
/// `USIR_SECURITY_KEY_IDENTITY_NEWER` for one that cannot be read.
pub async fn account(secrets: &dyn SecretStore) -> Result<Option<UserId>> {
    match secrets.get(SECRET_NAME).await? {
        Some(secret) => Ok(Some(OwnKey::from_secret(&secret)?.own.user_id)),
        None => Ok(None),
    }
}

/// Deletes the key of `account`, or whatever key is there. The key of another
/// account stays; one that cannot be read goes either way.
pub async fn delete(secrets: &dyn SecretStore, account: Option<&UserId>) -> Result<()> {
    if let Some(account) = account
        && let Ok(stored) = self::account(secrets).await
        && stored.as_ref() != Some(account)
    {
        return Ok(());
    }
    secrets.delete(SECRET_NAME).await
}
