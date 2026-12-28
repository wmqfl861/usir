// SPDX-License-Identifier: AGPL-3.0-only

//! How contacts hear that a key identity has replaced its key
//! (`identity.md`, "更换通知"): the notice that this device has for those of
//! its user, and what the notice of one changes here.

use std::sync::atomic::Ordering;

use serde_json::json;
use usir_types::Result;
use usir_types::identity::{IdentityEvent, IdentityPublicKey, OwnDeclaration, RotationNotice};
use usir_types::matrix::ToDeviceEvent;

use super::{DeviceIdentity, Shown, keys_of, lock};
use crate::own::Own;

/// The version of the notices that this app writes.
const VERSION: u64 = 1;

impl DeviceIdentity {
    /// A look at the own profile has just given `found`, with the key identity
    /// `own`. Says so when there is a notice from now on.
    pub(super) fn note_declared(&self, found: OwnDeclaration, own: &Own) {
        let is_declared = found == OwnDeclaration::Published && own.is_rotated();
        let declared = is_declared.then(|| own.chain.current_key());
        let before = std::mem::replace(&mut *lock(&self.declared), declared);
        if declared.is_some() && declared != before {
            self.send(IdentityEvent::RotationDeclared);
        }
    }

    /// See [`IdentityProvider::rotation_notice`].
    ///
    /// [`IdentityProvider::rotation_notice`]: usir_types::IdentityProvider::rotation_notice
    pub(super) async fn own_notice(&self) -> Result<Option<RotationNotice>> {
        let Some(declared) = *lock(&self.declared) else {
            return Ok(None);
        };
        let own = self.own_session().await?;
        // The key may have been replaced once more since.
        if own.chain.current_key() != declared {
            return Ok(None);
        }
        let declaration = self.last_signed().await?;
        Ok(declaration.map(|declaration| RotationNotice {
            rotations: own.identity().rotations,
            content: json!({ "v": VERSION, "user_id": own.user_id, "declaration": declaration.to_json() }),
        }))
    }

    /// The account that sent `event` says that it has replaced its key.
    ///
    /// Only the chain counts, and only as something seen: the profile says
    /// which master key goes with it, and the user confirms both. One of an
    /// account that this device does not know says nothing, and is not worth
    /// checking its signatures.
    pub(super) async fn on_rotation_notice(&self, event: &ToDeviceEvent) -> Result<()> {
        let now = self.clock.now();
        self.remember(&event.sender, |contact| {
            let chain = contact.is_remembered().then(|| chain_in(event)).flatten();
            let events = chain.map(|chain| contact.hear(&chain, now)).unwrap_or_default();
            if !events.is_empty()
                && let Some(checks) = lock(&self.checking).get(&event.sender)
            {
                checks.heard.fetch_add(1, Ordering::Relaxed);
            }
            Ok(((), events))
        })
        .await
    }
}

/// The chain in the notice `event`. `None` when it is none of its sender, or
/// its declaration does not check out.
fn chain_in(event: &ToDeviceEvent) -> Option<Vec<IdentityPublicKey>> {
    let notice = &event.content;
    // What a later version adds does not change what the rest says.
    if notice["v"].as_u64() < Some(VERSION) || notice["user_id"] != event.sender.as_str() {
        return None;
    }
    let shown = Shown::read(&notice["declaration"], &event.sender)?;
    Some(keys_of(&shown.says))
}
