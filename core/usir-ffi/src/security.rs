// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and how safe the account is, as `usir-core` finds it.

use usir_core::online::{AccountDevice, Encryption, Security};
use usir_security::provider::{Concern, KeyInBackup, Recovery, Replacement, ReplacementStage};

use crate::api::security::{
    self, EncryptionState, KeyBackupCheck, KeyReplacement, OwnLink, RecoveryState, SecurityAlert, SecurityState,
};
use crate::api::task::TaskProgress;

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
        key_replacement: match security.key_replacement {
            Replacement::None => KeyReplacement::None,
            Replacement::Prepared { .. } => KeyReplacement::Prepared,
            Replacement::UnderWay => KeyReplacement::UnderWay,
        },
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
        Concern::KeyReplaced => SecurityAlert::KeyReplaced,
    }
}

/// How far replacing the key is, for its task.
pub(crate) fn progress(stage: ReplacementStage) -> TaskProgress {
    let stage = match stage {
        ReplacementStage::Submit => "submit",
        ReplacementStage::Identity => "identity",
        ReplacementStage::Messages => "messages",
    };
    TaskProgress {
        done: 0,
        total: None,
        stage: stage.to_owned(),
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

impl From<KeyInBackup> for KeyBackupCheck {
    fn from(found: KeyInBackup) -> Self {
        match found {
            KeyInBackup::Current => Self::Current,
            KeyInBackup::Next => Self::Next,
            KeyInBackup::Earlier => Self::Earlier,
            KeyInBackup::Other => Self::Other,
        }
    }
}
