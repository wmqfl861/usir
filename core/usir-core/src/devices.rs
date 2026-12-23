// SPDX-License-Identifier: AGPL-3.0-only

//! The real [`Devices`]: matrix-sdk, through `usir-matrix`.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_types::matrix::{Device, Devices};
use usir_types::{Clock, Result};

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
        let config = MatrixConfig::new(homeserver_url, store_dir).with_clock(Arc::clone(&self.clock));
        let client = MatrixClient::new(config, store_key).await?;
        Ok(Device::new(Arc::new(client)))
    }
}
