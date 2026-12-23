// SPDX-License-Identifier: AGPL-3.0-only

//! The device that this phone is, and what it is opened with again after a
//! restart.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use usir_security::b64;
use usir_types::matrix::{Device, Session};
use usir_types::server_api::ServerAddress;
use usir_types::{Result, Rng, SecretBytes, SecretStore, UsirError};
use zeroize::Zeroizing;

use super::file::DeviceEntry;
use super::places::{Kind, Place, Places};
use super::{Inner, Known, Login};
use crate::OsRng;

/// What the stores of a device are encrypted with.
pub(super) type StoreKey = Zeroizing<[u8; 32]>;

/// The secret of a device. The version of `account.json` counts for it too.
#[derive(Serialize, Deserialize)]
struct Secret {
    /// Base64url.
    store_key: String,
    session: Session,
}

impl Secret {
    /// The secret of the device of `entry`; `None` when it is damaged.
    fn read(secret: &SecretBytes, entry: &DeviceEntry) -> Option<(StoreKey, Session)> {
        let read: Self = serde_json::from_slice(secret.expose()).ok()?;
        let key = b64::decode_array(&Zeroizing::new(read.store_key))?;
        (read.session.device_id == entry.id).then(|| (Zeroizing::new(key), read.session))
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
    let secret = secrets.get(&stores.secret()).await?;
    let login = secret.and_then(|secret| Secret::read(&secret, &device));
    Ok(login.map(|(store_key, session)| KeptLogin {
        account: Known {
            server: entry.server,
            user_id: entry.user_id,
        },
        session,
        store_dir: places.dir(&stores),
        store_key,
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
    /// which has logged in.
    pub(super) async fn keep_device(&self, stores: &Place, key: &StoreKey, session: Session) -> Result<()> {
        let secret = Secret {
            store_key: b64::encode(&**key),
            session,
        };
        let secret = serde_json::to_vec(&secret).map_err(|_| UsirError::internal("the secret of a device"))?;
        self.secrets.put(&stores.secret(), SecretBytes::new(secret)).await
    }

    /// The device of `entry`, logged in as before; `None` when something that
    /// it needs is missing or damaged.
    pub(super) async fn open_device(&self, server: &ServerAddress, entry: &DeviceEntry) -> Option<Login> {
        let stores = Place::new(Kind::Device, &entry.stores);
        // In an empty directory this would be another device.
        if !self.places.is_filled(&stores).await.ok()? {
            return None;
        }
        let secret = self.secrets.get(&stores.secret()).await.ok()??;
        let (key, session) = Secret::read(&secret, entry)?;
        let dir = self.places.dir(&stores);
        let device = self.devices.open(&server.url, &dir, &key).await.ok()?;
        let api = self.servers.open(server, Some(&session.access_token));
        device.matrix.restore_session(session).await.ok()?;
        Some(Login {
            device_id: entry.id.clone(),
            device,
            server: api,
        })
    }
}
