// SPDX-License-Identifier: AGPL-3.0-only

//! Verifying a new device of the account with one that holds its keys: the
//! user compares what both show, and the new one gets the keys (R11-03,
//! "旧手机验证"). Part of [`CryptoGateway`](crate::CryptoGateway).
//!
//! It is Matrix's verification of a user's own devices with `m.sas.v1`, seven
//! emoji and nothing else:
//!
//! 1. The new device, which does not hold the account's private cross-signing
//!    keys, asks the others
//!    ([`request_verification`](crate::CryptoGateway::request_verification)).
//!    Those that hold them list the request
//!    ([`verification_requests`](crate::CryptoGateway::verification_requests)).
//! 2. The user accepts it on one of them
//!    ([`accept_verification`](crate::CryptoGateway::accept_verification)).
//! 3. Both show seven emoji, which come from the keys of both. The user says
//!    on each whether they are the same ([`DeviceVerification::confirm`]).
//! 4. The old device signs the new one with the account's self-signing key and
//!    sends it the three private cross-signing keys and the key of the key
//!    backup, encrypted for it.
//!
//! Everything goes through the server, which could be at the other end itself,
//! once for each phone. The emoji differ then, and only then the user can tell:
//! nothing before that proves who the other device is.
//!
//! All of this moves on when the device syncs
//! ([`sync_once`](crate::MatrixGateway::sync_once)) and when the user does
//! something, never by itself: whoever waits for a state keeps syncing. What
//! this device has to send and cannot, it sends with the next sync.
//!
//! A device takes part in one verification at a time:
//!
//! - When another device asks while a request is open here or a verification
//!   is under way, all of them end, as in other Matrix clients. The one that
//!   asks alone afterwards is heard.
//! - Whatever else changes the keys of this device ends its verification
//!   before it begins, also when it then fails:
//!   [`recover`](crate::CryptoGateway::recover),
//!   [`import_private_keys`](crate::CryptoGateway::import_private_keys), a
//!   reset of cross-signing, and the pause of a key rotation.
//! - It is lost when the app stops. The other device may still have it when
//!   the new one asks again, and then ends both; the next request works.

use async_trait::async_trait;
use futures::stream::BoxStream;

use crate::{DeviceId, Result};

/// The emoji that both devices show, by their numbers in the table of the
/// Matrix specification ("SAS method: emoji"), 0 to 63.
pub type Emoji = [u8; 7];

/// Another device of the account asks to be verified with this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationRequest {
    /// Opaque, for
    /// [`accept_verification`](crate::CryptoGateway::accept_verification).
    pub id: String,
    /// The device that asks.
    pub device_id: DeviceId,
    /// The name it gave itself, if any. It proves nothing.
    pub display_name: Option<String>,
}

/// Where a verification stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationState {
    /// The other device has not accepted yet, or the two exchange their keys.
    Waiting,
    /// Both devices show these emoji, in this order, until the user has said
    /// on both what they are. There is about a minute for that.
    Compare(Emoji),
    /// The user has said here that they are the same. The other device has not
    /// yet, or the keys are on their way.
    WaitingForOther,
    /// The new device holds the account's private cross-signing keys and is
    /// signed with them, and it has the key of the key backup if the other one
    /// had it
    /// ([`restore_room_keys_from_backup`](crate::CryptoGateway::restore_room_keys_from_backup)).
    ///
    /// The old device says so once the new one has the keys, so it keeps
    /// syncing until then. It knows the new one as signed by now, and
    /// encrypted to-device messages reach it.
    Done,
    /// It is over. As long as the user has not confirmed on both devices
    /// nothing has changed on either. After that the old one may have signed
    /// the new one, and have sent it the keys.
    Ended {
        /// The devices do not have the same: the user said that the emoji
        /// differ, or the keys that came were others than those that the emoji
        /// stand for. Somebody may be in between. False when it was cancelled
        /// or declined, or took too long.
        differed: bool,
    },
}

impl VerificationState {
    /// Whether nothing comes after this.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Done | Self::Ended { .. })
    }
}

/// A verification under way. Dropping it changes nothing: whoever gives up
/// calls [`Self::cancel`].
#[async_trait]
pub trait DeviceVerification: Send + Sync {
    /// The other device; `None` on the new device until one has accepted.
    fn other_device(&self) -> Option<DeviceId>;

    /// Where it stands now.
    fn state(&self) -> VerificationState;

    /// Where it stands now, then the newest state on every change: states that
    /// come faster than they are read are one. Ends after the final state.
    fn states(&self) -> BoxStream<'static, VerificationState>;

    /// The user has compared the emoji: `same` or not. Different ones end it
    /// on both devices.
    ///
    /// Fails with `InvalidInput` unless the state is
    /// [`VerificationState::Compare`]. A server that cannot be reached is no
    /// error.
    async fn confirm(&self, same: bool) -> Result<()>;

    /// Ends it on both devices. Does nothing once it is over. A server that
    /// cannot be reached is no error.
    async fn cancel(&self) -> Result<()>;
}
