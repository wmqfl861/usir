// SPDX-License-Identifier: AGPL-3.0-only

//! The key of the key identity on this phone, for whoever has neither a login
//! nor an archive: `usir-core` while the app starts, when the archive cannot
//! be opened, and to log out.
//!
//! A [`DeviceIdentity`](crate::provider::DeviceIdentity) remembers what it
//! has read of the key. So the one of the account is gone when [`delete`] is
//! called.

use usir_types::{Result, SecretStore, UserId};

use crate::contacts;
use crate::own::{OwnKey, SECRET_NAME};

/// The account whose key is on this phone; `None` when there is no key.
///
/// Fails with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when the key cannot be
/// read, and with `USIR_SECURITY_KEY_IDENTITY_NEWER` when a newer version of
/// the app stored it.
pub async fn account(secrets: &dyn SecretStore) -> Result<Option<UserId>> {
    let Some(secret) = secrets.get(SECRET_NAME).await? else {
        return Ok(None);
    };
    Ok(Some(OwnKey::from_secret(&secret)?.own.user_id))
}

/// Deletes the key of `account` from this phone once the user has logged out
/// of it. `None` when nobody knows any more which account was here: whatever
/// key there is goes.
///
/// So does a key that cannot be read, or that a newer version of the app
/// stored: no key stays behind. Only the key of another account does, which
/// the user has made and not registered yet. Does nothing when there is no
/// key, so that it can be called again.
pub async fn delete(secrets: &dyn SecretStore, account: Option<&UserId>) -> Result<()> {
    if let Some(account) = account {
        let Some(secret) = secrets.get(SECRET_NAME).await? else {
            return Ok(());
        };
        let of_another = match OwnKey::from_secret(&secret) {
            Ok(key) => key.own.user_id != *account,
            // Only that an account without a key never had it can be told.
            Err(_) => contacts::root_id(account).is_none(),
        };
        if of_another {
            return Ok(());
        }
    }
    secrets.delete(SECRET_NAME).await
}

#[cfg(test)]
mod tests {
    use usir_testkit::block_on;
    use usir_testkit::platform::{MemorySecretStore, SeededRng};
    use usir_types::identity::codes;
    use usir_types::{ErrorKind, SecretBytes};

    use super::*;
    use crate::seed::IdentitySeed;

    const ALICE: &str = "@uaaaaaaaaaaaaaaaa:hs1.usir.test";

    fn key(seed: u64) -> OwnKey {
        OwnKey::unrotated(IdentitySeed::generate(&SeededRng::new(seed)), "hs1.usir.test").unwrap()
    }

    /// A phone with `secret` where the key of a key identity is.
    async fn phone(secret: &[u8]) -> MemorySecretStore {
        let secrets = MemorySecretStore::new();
        let secret = SecretBytes::new(secret.to_vec());
        secrets.put(SECRET_NAME, secret).await.unwrap();
        secrets
    }

    async fn has_key(secrets: &MemorySecretStore) -> bool {
        secrets.get(SECRET_NAME).await.unwrap().is_some()
    }

    #[test]
    fn the_key_tells_whose_it_is() {
        block_on(async {
            assert_eq!(account(&MemorySecretStore::new()).await.unwrap(), None);
            let key = key(1);
            let secret = key.to_secret();
            let secrets = phone(secret.expose()).await;
            assert_eq!(account(&secrets).await.unwrap(), Some(key.own.user_id));

            let cut = &secret.expose()[..secret.expose().len() - 1];
            let error = account(&phone(cut).await).await.unwrap_err();
            assert_eq!(error.code, codes::KEY_IDENTITY_UNREADABLE);
            let error = account(&phone(&[2; 40]).await).await.unwrap_err();
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::Unsupported, codes::KEY_IDENTITY_NEWER)
            );
        });
    }

    #[test]
    fn logging_out_leaves_no_key_of_the_account() {
        block_on(async {
            let (own, other) = (key(1), key(2));
            let own_id = own.own.user_id.clone();
            let secret = own.to_secret();
            let cut = &secret.expose()[..20];
            for readable_or_not in [secret.expose(), cut, &[2; 40]] {
                for account in [Some(&own_id), None] {
                    let secrets = phone(readable_or_not).await;
                    delete(&secrets, account).await.unwrap();
                    assert!(!has_key(&secrets).await);
                    // There is nothing left to do.
                    delete(&secrets, account).await.unwrap();
                }
            }
            // The one that waits to be registered stays.
            let secrets = phone(other.to_secret().expose()).await;
            delete(&secrets, Some(&own_id)).await.unwrap();
            assert_eq!(account(&secrets).await.unwrap(), Some(other.own.user_id));
        });
    }

    #[test]
    fn an_account_without_a_key_takes_none_along() {
        block_on(async {
            let alice = UserId::new(ALICE);
            let secret = key(1).to_secret();
            for of_another in [secret.expose(), &secret.expose()[..20], &[2; 40]] {
                let secrets = phone(of_another).await;
                delete(&secrets, Some(&alice)).await.unwrap();
                assert!(has_key(&secrets).await);
            }
        });
    }
}
