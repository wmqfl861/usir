// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and verifying two phones of an account with each other.

use std::sync::Arc;

use futures::StreamExt;
use futures::stream::BoxStream;
use tokio::runtime::Handle;
use usir_types::UsirError;
use usir_types::verification::{self, DeviceVerification};

use crate::api::security::{VerificationEmoji, VerificationRequest, VerificationState};
use crate::core::Core;

/// The emoji by their numbers (Matrix, "SAS method: emoji"), with the variation
/// selectors that the table there has.
const EMOJI: [&str; 64] = [
    "🐶", "🐱", "🦁", "🐎", "🦄", "🐷", "🐘", "🐰", "🐼", "🐓", "🐧", "🐢", "🐟", "🐙", "🦋", "🌷", "🌳", "🌵", "🍄",
    "🌏", "🌙", "☁️", "🔥", "🍌", "🍎", "🍓", "🌽", "🍕", "🎂", "❤️", "😀", "🤖", "🎩", "👓", "🔧", "🎅", "👍", "☂️",
    "⌛", "⏰", "🎁", "💡", "📕", "✏️", "📎", "✂️", "🔒", "🔑", "🔨", "☎️", "🏁", "🚂", "🚲", "✈️", "🚀", "🏆", "⚽",
    "🎸", "🎺", "🔔", "⚓", "🎧", "📁", "📌",
];

/// A verification that the app shows. It ends on both phones when the app
/// drops it.
pub(crate) struct Verification {
    verification: Arc<dyn DeviceVerification>,
    runtime: Handle,
}

impl Verification {
    /// This phone is new, and asks the old one.
    pub(crate) async fn ask(core: &Core) -> Result<Self, UsirError> {
        let verification = core.online.request_verification().await?;
        Ok(Self::new(core, verification))
    }

    /// This is the old phone, and the user accepts the request with this ID.
    pub(crate) async fn accept(core: &Core, request_id: &str) -> Result<Self, UsirError> {
        let verification = core.online.accept_verification(request_id).await?;
        Ok(Self::new(core, verification))
    }

    fn new(core: &Core, verification: Arc<dyn DeviceVerification>) -> Self {
        Self {
            verification,
            runtime: core.runtime.clone(),
        }
    }

    /// Where it stands, then every change until it is over. Somebody has to
    /// read this, or the phones do not get to the end.
    pub(crate) fn states(&self) -> BoxStream<'static, VerificationState> {
        self.verification.states().map(Into::into).boxed()
    }

    pub(crate) async fn confirm(&self, same: bool) -> Result<(), UsirError> {
        self.verification.confirm(same).await
    }

    pub(crate) async fn cancel(&self) -> Result<(), UsirError> {
        self.verification.cancel().await
    }
}

impl Drop for Verification {
    fn drop(&mut self) {
        let verification = Arc::clone(&self.verification);
        self.runtime.spawn(async move { verification.cancel().await });
    }
}

impl From<verification::VerificationState> for VerificationState {
    fn from(state: verification::VerificationState) -> Self {
        use verification::VerificationState as State;
        match state {
            State::Waiting => Self::Waiting,
            State::Compare(emoji) => Self::Compare {
                emoji: emoji.map(emoji_of).into(),
            },
            State::WaitingForOther => Self::WaitingForOther,
            State::Done => Self::Done,
            State::Ended { differed } => Self::Ended { differed },
        }
    }
}

fn emoji_of(number: u8) -> VerificationEmoji {
    VerificationEmoji {
        symbol: EMOJI[usize::from(number)].to_owned(),
        number: number.into(),
    }
}

/// The new phones that ask this one, and wait for an answer.
pub(crate) fn requests(core: &Core) -> BoxStream<'static, Vec<VerificationRequest>> {
    let requests = core.online.verification_requests();
    requests
        .map(|requests| requests.into_iter().map(Into::into).collect())
        .boxed()
}

impl From<verification::VerificationRequest> for VerificationRequest {
    fn from(request: verification::VerificationRequest) -> Self {
        Self {
            request_id: request.id,
            device_id: request.device_id.into_string(),
            device_name: request.display_name.filter(|name| !name.trim().is_empty()),
        }
    }
}

#[cfg(test)]
mod tests;
