// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and moving everything from the old phone to the new one, face to
//! face.

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_core::backup_files::{Progress, Stage};
use usir_security::links::Site;
use usir_security::links::entry::{Entry, Step};
use usir_security::migration::{self, Migration, State};
use usir_types::UsirError;

use crate::api::backup::{MigrationQrCode, MigrationState};
use crate::core::Core;

/// A migration that the app shows, on either phone. It ends on both when the
/// app drops it.
pub(crate) struct Moving(Migration);

impl Moving {
    /// This phone is the new one, and waits for the old one.
    pub(crate) async fn receive(core: &Core) -> Result<Self, UsirError> {
        let moving = core.online.receive_from_old_phone(core.nearby.clone()).await?;
        Ok(Self(moving))
    }

    /// This is the old phone, and the user has scanned `link`.
    pub(crate) async fn send(core: &Core, link: &str) -> Result<Self, UsirError> {
        let own = core.user_id();
        let Step::Migrate(code) = Site::OFFICIAL.step(link, Entry::MigrationScan, own.as_deref())? else {
            return Err(UsirError::invalid_input("this is not the QR code of a new phone"));
        };
        let moving = core.online.send_to_new_phone(core.nearby.clone(), code).await?;
        Ok(Self(moving))
    }

    /// Where it stands, then every change until it is over.
    pub(crate) fn states(&self) -> BoxStream<'static, MigrationState> {
        self.0.states().map(Into::into).boxed()
    }

    pub(crate) fn enter_numbers(&self, typed: &str) -> Result<bool, UsirError> {
        self.0.enter_digits(typed)
    }

    pub(crate) fn cancel(&self) {
        self.0.cancel();
    }
}

impl From<State> for MigrationState {
    fn from(state: State) -> Self {
        match state {
            State::ShowCode {
                link,
                device_id,
                expires,
            } => Self::ShowQrCode {
                code: MigrationQrCode {
                    content: link.to_string(),
                    device_id: device_id.into_string(),
                    expires_at_ms: expires.as_millis(),
                },
            },
            State::Connecting => Self::Connecting,
            State::ShowDigits { digits } => Self::ShowNumbers { digits },
            State::EnterDigits => Self::EnterNumbers,
            State::Transferring { done, total, stage } => {
                let stage = match stage {
                    migration::Stage::Keys => Stage::Keys,
                    migration::Stage::Messages => Stage::Messages,
                    migration::Stage::Files => Stage::Files,
                };
                let progress = Progress { stage, done, total };
                Self::Transferring {
                    progress: progress.into(),
                }
            }
            State::Done { imported } => Self::Done {
                report: imported.into(),
            },
            State::Failed { error } => Self::Failed { error },
        }
    }
}

#[cfg(test)]
mod tests;
