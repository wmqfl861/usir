// SPDX-License-Identifier: AGPL-3.0-only

//! Verifying a new phone of the account with the old one, as the user sees it
//! (`sealed-record.md`, "交给别的设备"). C2 does it
//! ([`usir_types::verification`]) and hands over the account's private keys.
//! It does not know the record key, which follows here, together with what the
//! old phone remembers of the account's recovery keys and passwords: neither
//! phone says that it is done before that.
//!
//! It has to be then and there: once the new phone has taken the account
//! over, the old one is logged out.

use std::pin::pin;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::channel::oneshot;
use futures::future::{FutureExt, Shared, ready, select};
use futures::stream::{self, BoxStream, StreamExt};
use usir_types::clock::timeout;
use usir_types::identity::IdentityProvider as _;
use usir_types::verification::{DeviceVerification, VerificationState};
use usir_types::{DeviceId, Result};

use super::{DeviceIdentity, lock, rotation_under_way};

/// How long the old phone tries to send the record key, and how long the new
/// one waits for it: as long as they wait for any other message of each other.
pub(super) const TIME_TO_HAND_OVER: Duration = Duration::from_secs(60);

/// How long until either asks the server again, when that did not work.
pub(super) const TIME_TO_TRY_AGAIN: Duration = Duration::from_secs(5);

impl DeviceIdentity {
    /// Asks the account's other phone to verify this one, which is new, like
    /// [`CryptoGateway::request_verification`]. It is done
    /// ([`VerificationState::Done`]) once this phone has everything that the
    /// other one has for it: the private keys of the account, the key of the
    /// key backup and the record key, with which comes by what to know the
    /// recovery keys and passwords again that the account has had.
    ///
    /// The record key comes last. This phone waits a minute for it, and is
    /// done without it then: the old one may have none itself. When the
    /// account has none, or this is the phone of a key identity, which reads
    /// it from secret storage, it does not wait.
    ///
    /// That last step is taken only while somebody reads
    /// [`DeviceVerification::states`], and needs [`DeviceIdentity::handle`]
    /// to get what the syncs bring. Whoever reads them holds this provider
    /// meanwhile, and its archive with it. The verification itself does not:
    /// the app can keep it as long as it likes.
    ///
    /// Fails besides with `Unavailable` [`KEY_ROTATION_UNDER_WAY`] on the
    /// phone of a key identity that has replaced its key, until this holds the
    /// encryption identity that goes with the present one: it makes that by
    /// itself ([`Self::set_up_with`]), and the other phone may only have the
    /// one from before.
    ///
    /// [`CryptoGateway::request_verification`]: usir_types::CryptoGateway::request_verification
    /// [`KEY_ROTATION_UNDER_WAY`]: usir_types::matrix::codes::KEY_ROTATION_UNDER_WAY
    pub async fn request_verification(self: &Arc<Self>) -> Result<Arc<dyn DeviceVerification>> {
        self.check_takes_no_replaced_keys().await?;
        let keys = self.crypto.request_verification().await?;
        Ok(self.with_the_record_key(keys, false))
    }

    /// Accepts the request of a new phone with this ID, like
    /// [`CryptoGateway::accept_verification`]. It is done once the new phone
    /// has the private keys and this one has sent it the record key, if it
    /// has it. It tries that for a minute. For the rest see
    /// [`Self::request_verification`].
    ///
    /// [`CryptoGateway::accept_verification`]: usir_types::CryptoGateway::accept_verification
    pub async fn accept_verification(self: &Arc<Self>, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        self.check_takes_no_replaced_keys().await?;
        let keys = self.crypto.accept_verification(id).await?;
        Ok(self.with_the_record_key(keys, true))
    }

    /// See [`Self::request_verification`].
    async fn check_takes_no_replaced_keys(&self) -> Result<()> {
        let own = self.public().await?.map(|public| public.own);
        match own.is_some_and(|own| own.is_rotated()) && self.crypto.held_master_key().await?.is_none() {
            true => Err(rotation_under_way()),
            false => Ok(()),
        }
    }

    fn with_the_record_key(
        self: &Arc<Self>,
        keys: Arc<dyn DeviceVerification>,
        gives: bool,
    ) -> Arc<dyn DeviceVerification> {
        let (waits, over) = oneshot::channel();
        Arc::new(Verification(Arc::new(Steps {
            identity: Arc::downgrade(self),
            keys,
            gives,
            waits: Mutex::new(Some(waits)),
            over: over.shared(),
        })))
    }

    /// Completes once this phone has the record key, or waits for none.
    async fn takes_record_key(&self) {
        // Before it looks, or it would miss a key that comes right after that.
        let mut events = self.subscribe();
        loop {
            match self.waits_for_record_key().await {
                Ok(true) if events.next().await.is_some() => {}
                Err(error) if error.is_retryable() => self.clock.sleep(TIME_TO_TRY_AGAIN).await,
                _ => return,
            }
        }
    }

    /// Completes once this phone has sent the record key to `other`, if it
    /// has it, or cannot.
    async fn gives_record_key(&self, other: &DeviceId) {
        loop {
            match self.give_record_key(other).await {
                Ok(true) => return,
                Err(error) if !error.is_retryable() => return,
                _ => self.clock.sleep(TIME_TO_TRY_AGAIN).await,
            }
        }
    }
}

/// A verification for whoever asked for it.
struct Verification(Arc<Steps>);

struct Steps {
    identity: Weak<DeviceIdentity>,
    /// The verification of C2, which is done with the private keys.
    keys: Arc<dyn DeviceVerification>,
    /// This is the old phone, which gives the record key.
    gives: bool,
    /// While it is here, the record key is still to follow.
    waits: Mutex<Option<oneshot::Sender<()>>>,
    /// Completes when that is over.
    over: Shared<oneshot::Receiver<()>>,
}

impl Steps {
    /// `state` of C2 as the user sees it.
    fn shown(&self, state: VerificationState) -> VerificationState {
        match state {
            VerificationState::Done if lock(&self.waits).is_some() => VerificationState::WaitingForOther,
            state => state,
        }
    }

    /// The private keys are there. The record key follows, or a minute goes
    /// by, or the user has had enough of it.
    async fn hand_over(&self) {
        let record_key = async {
            let Some(identity) = self.identity.upgrade() else {
                return;
            };
            let work = async {
                if !self.gives {
                    identity.takes_record_key().await;
                } else if let Some(other) = self.keys.other_device() {
                    identity.gives_record_key(&other).await;
                }
            };
            let _ = timeout(&*identity.clock, TIME_TO_HAND_OVER, work).await;
        };
        select(pin!(record_key), self.over.clone()).await;
        self.stop_waiting();
    }

    fn stop_waiting(&self) {
        lock(&self.waits).take();
    }
}

#[async_trait]
impl DeviceVerification for Verification {
    fn other_device(&self) -> Option<DeviceId> {
        self.0.keys.other_device()
    }

    fn state(&self) -> VerificationState {
        self.0.shown(self.0.keys.state())
    }

    fn states(&self) -> BoxStream<'static, VerificationState> {
        let steps = self.0.clone();
        let states = self.0.keys.states().flat_map(move |state| {
            let shown = steps.shown(state);
            let steps = steps.clone();
            let last = (shown != state).then_some(async move {
                steps.hand_over().await;
                state
            });
            stream::iter([shown])
                .chain(stream::iter(last).then(|last| last))
                .boxed()
        });
        let mut before = None;
        states
            .filter(move |state| ready(before.replace(*state) != Some(*state)))
            .boxed()
    }

    async fn confirm(&self, same: bool) -> Result<()> {
        self.0.keys.confirm(same).await
    }

    async fn cancel(&self) -> Result<()> {
        self.0.keys.cancel().await?;
        // What was handed over stays: only the rest is not waited for.
        self.0.stop_waiting();
        Ok(())
    }
}
