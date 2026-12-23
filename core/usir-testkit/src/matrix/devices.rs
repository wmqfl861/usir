// SPDX-License-Identifier: AGPL-3.0-only

//! [`FakeDevices`]: the devices of a phone on [`FakeMatrix`] servers.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use usir_types::matrix::{Device, Devices};
use usir_types::{Result, UsirError};

use super::FakeMatrix;

/// The fake of [`Devices`]. A device has a directory here too, with only one
/// file in it: a stand-in for the stores of the real one, which does not open
/// with another key, nor once a test has written something else into it. What a
/// device knows is with the [`FakeMatrix`].
#[derive(Clone, Default)]
pub struct FakeDevices {
    servers: Arc<Mutex<BTreeMap<String, FakeMatrix>>>,
}

impl FakeDevices {
    /// The file in the directory of a device.
    pub const FILE: &str = "fake-device";

    /// No server yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// `server` can be reached from now on, at the address that
    /// [`crate::server_api::FakeServers`] gives for it.
    pub fn add(&self, server: &FakeMatrix) {
        let url = format!("https://{}", server.server_name());
        self.lock().insert(url, server.clone());
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, FakeMatrix>> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl Devices for FakeDevices {
    async fn open(&self, homeserver_url: &str, store_dir: &Path, store_key: &[u8; 32]) -> Result<Device> {
        let failed = |e: io::Error| UsirError::internal(format!("the stores of a device: {}", e.kind()));
        let file = store_dir.join(Self::FILE);
        match fs::read(&file) {
            Ok(key) if key == store_key => {}
            Ok(_) => return Err(UsirError::internal("this key does not open the stores")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(store_dir).map_err(failed)?;
                fs::write(&file, store_key).map_err(failed)?;
            }
            Err(e) => return Err(failed(e)),
        }
        let server = self.lock().get(homeserver_url).cloned();
        let server = server.ok_or_else(|| UsirError::internal("no server at that address"))?;
        Ok(Device::new(Arc::new(server.client())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_device_opens_with_its_own_key_only() {
        let server = FakeMatrix::new("fake.usir.test");
        let devices = FakeDevices::new();
        devices.add(&server);
        let dir = tempfile::tempdir().unwrap();
        let (url, store) = ("https://fake.usir.test", dir.path().join("store"));

        let new = devices.open(url, &store, &[1; 32]).await.unwrap();
        let login = server.login_token("alice");
        let session = new.matrix.login_with_token(&login.login_token, &login.device_id);
        let session = session.await.unwrap();
        assert!(devices.open(url, &store, &[2; 32]).await.is_err());

        let again = devices.open(url, &store, &[1; 32]).await.unwrap();
        again.matrix.restore_session(session).await.unwrap();
        assert_eq!(again.matrix.logged_in_devices().await.unwrap().len(), 1);

        fs::write(store.join(FakeDevices::FILE), "damaged").unwrap();
        assert!(devices.open(url, &store, &[1; 32]).await.is_err());
        assert!(devices.open("https://other.test", &store, &[1; 32]).await.is_err());
    }
}
