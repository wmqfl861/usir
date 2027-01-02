// SPDX-License-Identifier: AGPL-3.0-only

//! The device that this phone is, and what it is opened with again after a
//! restart.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use usir_security::b64;
use usir_store::ArchiveConfig;
use usir_types::archive::codes as archive_codes;
use usir_types::matrix::{Device, Session};
use usir_types::server_api::ServerAddress;
use usir_types::{Result, Rng, SecretBytes, SecretStore, UsirError};
use zeroize::Zeroizing;

use super::file::DeviceEntry;
use super::places::{Kind, Place, Places};
use super::{Inner, Known, Login, LoginIdentity};
use crate::OsRng;

/// What the stores of a device are encrypted with.
pub(super) type StoreKey = Zeroizing<[u8; 32]>;

/// The secret of a device. The version of `account.json` counts for it too.
#[derive(Serialize, Deserialize)]
struct Secret {
    /// Base64url.
    store_key: String,
    session: Session,
    /// How the user logged in. The archive says that; this is for one that
    /// has lost it ([`Account::repair_archive`](super::Account::repair_archive)).
    identity: Option<LoginIdentity>,
}

impl Secret {
    /// The secret of the device of `entry`; `None` when it is damaged.
    fn read(secret: &SecretBytes, entry: &DeviceEntry) -> Option<(StoreKey, Session)> {
        let read: Self = serde_json::from_slice(secret.expose()).ok()?;
        let key = b64::decode_array(&Zeroizing::new(read.store_key))?;
        (read.session.device_id == entry.id).then(|| (Zeroizing::new(key), read.session))
    }

    /// The secret of the device of `entry` in `stores`, as `secrets` has it.
    /// `None` when it is missing or damaged, or cannot be read and nobody
    /// says that this will pass: then the user can log in again, and has the
    /// messages meanwhile. Fails when it only cannot be read right now, such
    /// as before the user has unlocked the phone after a restart.
    async fn kept(
        secrets: &dyn SecretStore,
        stores: &Place,
        entry: &DeviceEntry,
    ) -> Result<Option<(StoreKey, Session)>> {
        match secrets.get(&stores.secret()).await {
            Ok(secret) => Ok(secret.and_then(|secret| Self::read(&secret, entry))),
            Err(e) if e.is_retryable() => Err(e),
            Err(_) => Ok(None),
        }
    }
}

/// What this phone is logged in with, as [`kept_login`] finds it.
pub struct KeptLogin {
    /// The account.
    pub account: Known,
    /// The device, with its tokens.
    pub session: Session,
    /// Where its stores are.
    pub store_dir: PathBuf,
    /// What they are encrypted with.
    pub store_key: Zeroizing<[u8; 32]>,
    /// Where the account's messages are, for whoever looks something up
    /// there ([`SqlArchive::open_to_read`](usir_store::SqlArchive::open_to_read)).
    pub archive: ArchiveConfig,
}

/// Reads what this phone is logged in with, for whoever looks at a message
/// while the app is not open (docs/adr/0020). `data_dir` and `secrets` are the
/// app's; nothing there is changed.
///
/// `None` when nobody is logged in, also when the login is damaged, which the
/// app tells the user. Fails when what is there cannot be read.
pub async fn kept_login(data_dir: &Path, secrets: &Arc<dyn SecretStore>) -> Result<Option<KeptLogin>> {
    let rng: Arc<dyn Rng> = Arc::new(OsRng);
    let places = Places::new(data_dir, secrets, &rng);
    let file = places.read().await?;
    let file = file.map_err(|_| UsirError::internal("the account of this phone cannot be read"))?;
    let (None, Some(entry)) = (file.ended, file.account) else {
        return Ok(None);
    };
    let Some(device) = entry.device else { return Ok(None) };
    let stores = Place::new(Kind::Device, &device.stores);
    let login = Secret::kept(&**secrets, &stores, &device).await?;
    Ok(login.map(|(store_key, session)| KeptLogin {
        account: Known {
            server: entry.server,
            user_id: entry.user_id,
        },
        session,
        store_dir: places.dir(&stores),
        store_key,
        archive: places.archive(&Place::new(Kind::Archive, &entry.archive)),
    }))
}

impl Inner {
    /// A new device in `stores`, which is empty. It is not logged in yet.
    pub(super) async fn new_device(&self, server: &ServerAddress, stores: &Place) -> Result<(Device, StoreKey)> {
        let mut key = StoreKey::default();
        self.rng.fill_bytes(&mut *key);
        let device = self.devices.open(&server.url, &self.places.dir(stores), &key).await?;
        Ok((device, key))
    }

    /// Keeps what [`Self::open_device`] needs for the device in `stores`,
    /// which has logged in with `identity`.
    pub(super) async fn keep_device(
        &self,
        stores: &Place,
        key: &StoreKey,
        session: Session,
        identity: &LoginIdentity,
    ) -> Result<()> {
        let secret = Secret {
            store_key: b64::encode(&**key),
            session,
            identity: Some(identity.clone()),
        };
        let secret = serde_json::to_vec(&secret).map_err(|_| UsirError::internal("the secret of a device"))?;
        self.secrets.put(&stores.secret(), SecretBytes::new(secret)).await
    }

    /// How the user logged in to the device of `entry`, if that can be read.
    pub(super) async fn identity_of(&self, entry: &DeviceEntry) -> Option<LoginIdentity> {
        /// Of a [`Secret`] only that.
        #[derive(Deserialize)]
        struct Read {
            identity: Option<LoginIdentity>,
        }
        let stores = Place::new(Kind::Device, &entry.stores);
        let secret = self.secrets.get(&stores.secret()).await.ok()??;
        serde_json::from_slice::<Read>(secret.expose()).ok()?.identity
    }

    /// The device of `entry`, logged in as before, without what the server can
    /// give once more when its stores are damaged
    /// ([`Devices::mend`](usir_types::matrix::Devices::mend)). `None` when
    /// something that it needs is missing or damaged, and as long as somebody
    /// still has it from before ([`Inner::let_go`]). Fails while the phone's
    /// secure storage cannot be read, and while the stores cannot be opened
    /// although nothing is wrong with them.
    pub(super) async fn open_device(&self, server: &ServerAddress, entry: &DeviceEntry) -> Result<Option<Login>> {
        let stores = Place::new(Kind::Device, &entry.stores);
        // In an empty directory this would be another device.
        if !self.is_let_go() || !self.places.is_filled(&stores).await.unwrap_or_default() {
            return Ok(None);
        }
        let Some((key, session)) = Secret::kept(&*self.secrets, &stores, entry).await? else {
            return Ok(None);
        };
        let dir = self.places.dir(&stores);
        let mut opened = self.open_stores(server, &dir, &key, &session).await;
        if opened.as_ref().is_err_and(|e| !passes(e)) && self.devices.mend(&dir).await.is_ok() {
            opened = self.open_stores(server, &dir, &key, &session).await;
        }
        match opened {
            Ok(login) => Ok(Some(login)),
            Err(e) if passes(&e) => Err(e),
            // Nobody can tell whether what is wrong with the stores will
            // pass. The messages are there to read all the same.
            Err(_) => Ok(None),
        }
    }

    /// The device of `session`, whose stores are in `dir`.
    async fn open_stores(
        &self,
        server: &ServerAddress,
        dir: &Path,
        key: &StoreKey,
        session: &Session,
    ) -> Result<Login> {
        let device = self.devices.open(&server.url, dir, key).await?;
        let server = self.servers.open(server, Some(&session.access_token));
        device.matrix.restore_session(session.clone()).await?;
        Ok(Login {
            device_id: session.device_id.clone(),
            device,
            server,
        })
    }
}

/// Whether the stores open later, although they do not now. They do once the
/// user has made space. Whoever logs in again instead has another device,
/// without the keys of this one.
fn passes(e: &UsirError) -> bool {
    e.is_retryable() || e.code == archive_codes::STORAGE_FULL
}
