// SPDX-License-Identifier: AGPL-3.0-only

//! What the server keeps about the account, as `client-governance.yaml` has
//! it.

use serde::Deserialize;
use serde_json::{Map, Value};
use usir_types::Result;
use usir_types::server_api::{OwnDataPage, ServerAddress};

use super::{Answer, Wire};

/// The answer of `getOwnData`.
#[derive(Deserialize)]
pub(crate) struct Page {
    data: Map<String, Value>,
    next_cursor: Option<String>,
}

impl Wire<OwnDataPage> for Page {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<OwnDataPage> {
        Ok(OwnDataPage {
            sections: self.data,
            next_cursor: self.next_cursor,
        })
    }
}
