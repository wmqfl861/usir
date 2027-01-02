// SPDX-License-Identifier: AGPL-3.0-only

//! The real [`Devices`]: matrix-sdk, through `usir-matrix`.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_types::matrix::{Device, Devices};
use usir_types::{Clock, Result};

use crate::disk::blocking;

/// See the module documentation. [`install_tls_provider`] comes first.
///
/// [`install_tls_provider`]: crate::install_tls_provider
pub struct MatrixDevices {
    clock: Arc<dyn Clock>,
}

impl MatrixDevices {
    /// Devices that go by `clock`.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

#[async_trait]
impl Devices for MatrixDevices {
    async fn open(&self, homeserver_url: &str, store_dir: &Path, store_key: &[u8; 32]) -> Result<Device> {
        let mut config = MatrixConfig::new(homeserver_url, store_dir).with_clock(Arc::clone(&self.clock));
        config.device_display_name = kind_of_phone().map(ToOwned::to_owned);
        let client = MatrixClient::new(config, store_key).await?;
        Ok(Device::new(Arc::new(client)))
    }

    async fn mend(&self, store_dir: &Path) -> Result<()> {
        let dir = store_dir.to_owned();
        blocking("mend the stores", move || Ok(usir_matrix::mend(&dir))).await?
    }
}

/// What a new device is called among those of its account, until its owner
/// calls it something else. The model of the phone, or the name that its owner
/// has given it, would tell the server and everybody who talks to the account
/// more than they need. "iOS" for an iPhone as well as for an iPad. `None` on
/// what is not a phone.
fn kind_of_phone() -> Option<&'static str> {
    match std::env::consts::OS {
        "android" => Some("Android"),
        "ios" => Some("iOS"),
        _ => None,
    }
}
