// SPDX-License-Identifier: AGPL-3.0-only

//! Push: which phones the account's homeserver tells that something has
//! arrived.
//!
//! A registration ("pusher" in Matrix) names the push gateway and where the
//! push service finds the phone. What the app writes into one for each push
//! service is in `contracts/events/push/README.md`; `usir-notify` makes them
//! from what the phone's system hands the app.
//!
//! WP9 defines this interface. `usir-matrix` implements it beside
//! [`MatrixGateway`](crate::MatrixGateway), and so does the fake,
//! `usir_testkit::matrix::FakeMatrixClient`.

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::Result;

/// Error codes of registering for push, besides those of every module
/// ([`crate::error::codes`]).
pub mod codes {
    /// `Unsupported`: the project's push gateway does not send to the push
    /// service that the user's UnifiedPush distributor uses, so no signal
    /// would ever arrive. The user has to choose another one, or do without.
    pub const SERVICE_NOT_SUPPORTED: &str = "USIR_PUSH_SERVICE_NOT_SUPPORTED";
}

/// One registration for push.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pusher {
    /// The app and the way to it, as the push gateway knows them; at most 64
    /// characters. With `pushkey` it identifies the registration.
    pub app_id: String,
    /// Where the push service finds this phone; at most 512 bytes. Whoever
    /// knows it can have the gateway send to the phone.
    pub pushkey: String,
    /// The app's name, for a user who looks at the registrations of the
    /// account.
    pub app_display_name: String,
    /// The phone's name, for the same.
    pub device_display_name: String,
    /// The ID of the device that the registration belongs to, by which a
    /// device knows its own again; Matrix leaves this field to the app. `None`
    /// for one that another app made without it.
    pub profile_tag: Option<String>,
    /// The language of the notices, such as `zh-Hans`.
    pub lang: String,
    /// `data` of the registration
    /// (`contracts/events/push/pusher-data.schema.json`). Can hold secrets of
    /// the phone, like `pushkey`.
    pub data: Map<String, Value>,
}

/// Never shows where the phone is reached.
impl fmt::Debug for Pusher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pusher")
            .field("app_id", &self.app_id)
            .finish_non_exhaustive()
    }
}

/// The registrations of this account on its homeserver.
///
/// The server drops one by itself when its device logs out, and when the push
/// gateway answers that the push service no longer knows the phone.
#[async_trait]
pub trait Pushers: Send + Sync {
    /// Every registration of the account with a push gateway, those of its
    /// other devices and other apps included.
    async fn pushers(&self) -> Result<Vec<Pusher>>;

    /// Registers, or replaces the registration with the same `app_id` and
    /// `pushkey`. Another account on the same server loses its registration
    /// with them: the phone has changed hands.
    async fn set_pusher(&self, pusher: &Pusher) -> Result<()>;

    /// Ends the registration with this `app_id` and `pushkey`; does nothing
    /// when there is none.
    async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn debug_hides_where_the_phone_is_reached() {
        let data = json!({ "endpoint": "https://push.example/secret", "auth": "secret" });
        let pusher = Pusher {
            app_id: "org.usir.app.unifiedpush".into(),
            pushkey: "secret-key".into(),
            app_display_name: "U社".into(),
            device_display_name: "secret phone".into(),
            profile_tag: Some("secret-device".into()),
            lang: "zh-Hans".into(),
            data: data.as_object().expect("an object").clone(),
        };
        let shown = format!("{pusher:?}");
        assert!(shown.contains("org.usir.app.unifiedpush"), "{shown}");
        assert!(!shown.contains("secret"), "{shown}");
    }
}
