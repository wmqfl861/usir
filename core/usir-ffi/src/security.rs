// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and how safe the account is, as `usir-core` finds it.

use usir_core::online::{AccountDevice, Encryption, Security};
use usir_security::provider::{Concern, KeyInBackup, Recovery};

use crate::api::security::{
    self, EncryptionState, KeyBackupCheck, KeyReplacement, OwnLink, RecoveryState, SecurityAlert, SecurityState,
};

/// Not all alerts can come yet: those about replacing the key do once WP4
/// brings that in, together with [`KeyReplacement`].
pub(crate) fn security_state(security: &Security) -> SecurityState {
    // The most urgent first, as in the enum.
    let mut alerts: Vec<_> = security.concerns.iter().map(alert).collect();
    if security.reminds_of_recovery {
        alerts.push(SecurityAlert::RecoveryMissing);
    }
    SecurityState {
        key_identity: security.is_key_identity,
        encryption: match security.encryption {
            Encryption::Unknown => EncryptionState::Unknown,
            Encryption::SettingUp => EncryptionState::SettingUp,
            Encryption::Ready => EncryptionState::Ready,
            Encryption::NotHeld => EncryptionState::NotHeld,
        },
        recovery: match security.recovery {
            _ if security.is_key_identity => RecoveryState::IdentityBackup,
            None => RecoveryState::Unknown,
            Some(Recovery::Missing) => RecoveryState::Missing,
            Some(Recovery::Key) => RecoveryState::Key,
            Some(Recovery::Password) => RecoveryState::Password,
        },
        key_replacement: KeyReplacement::None,
        alerts,
    }
}

fn alert(concern: &Concern) -> SecurityAlert {
    match concern {
        Concern::KeyLeaked => SecurityAlert::KeyLeaked,
        Concern::IdentityReplaced => SecurityAlert::IdentityReplaced,
        Concern::IdentityRebuilt => SecurityAlert::IdentityRebuilt,
        Concern::OldKeyUsed => SecurityAlert::OldKeyUsed,
        Concern::EarlierMessagesLost => SecurityAlert::EarlierMessagesLost,
        Concern::KeyUnreadable => SecurityAlert::KeyUnreadable,
        Concern::UpdateNeeded => SecurityAlert::UpdateNeeded,
    }
}

pub(crate) fn own_link(security: Security) -> OwnLink {
    OwnLink {
        link: security.link,
        show_qr_code: security.shows_qr_code,
    }
}

impl From<AccountDevice> for security::AccountDevice {
    fn from(device: AccountDevice) -> Self {
        Self {
            device_id: device.device_id.as_str().to_owned(),
            name: device.name,
            this_phone: device.is_this_phone,
            taking_over: device.is_taking_over,
            verified: device.is_verified,
            last_seen_at_ms: device.last_seen.map(|seen| seen.as_millis()),
        }
    }
}

/// That of a new key which is about to take the place of the present one comes
/// with that ([`KeyBackupCheck::Next`]).
impl From<KeyInBackup> for KeyBackupCheck {
    fn from(found: KeyInBackup) -> Self {
        match found {
            KeyInBackup::Current => Self::Current,
            KeyInBackup::Earlier => Self::Earlier,
            KeyInBackup::Other => Self::Other,
        }
    }
}
