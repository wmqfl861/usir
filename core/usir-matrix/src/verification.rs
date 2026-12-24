// SPDX-License-Identifier: AGPL-3.0-only

//! Verifying a new device of the account with one that holds its keys
//! ([`usir_types::verification`]), with the `m.sas.v1` of matrix-sdk.
//!
//! matrix-sdk does the cryptography: it takes what the other device sends
//! while it syncs, answers most of it itself, and makes the messages that the
//! user decides about. The [`Verifier`] leads it through one verification at
//! a time. After every sync it looks how far matrix-sdk is, does what comes
//! next and tells the app ([`Verifier::advance`]); what the app calls waits
//! for that and the other way round. A message that cannot be sent stays, and
//! goes first with the next sync.
//!
//! Where matrix-sdk alone is not enough:
//!
//! - A device drops the request of another one that it has not heard of yet,
//!   without a word, and that is so for one that was off: it learns of the new
//!   device and of its request with the same sync. So the request goes out
//!   again until somebody accepts it.
//! - matrix-sdk calls a verification done when both users have confirmed. What
//!   it was for comes after that: the old device uploads its signature of the
//!   new one, the new one asks for the private keys and the old one sends
//!   them. A device ignores for good who asks for keys before it has verified
//!   them, and matrix-sdk sends that together with the message that ends the
//!   verification, in any order. So the new device asks once the server shows
//!   the signature ([`SecretRequests`]): the old one has verified it then.
//! - The new device is done when it holds the keys. It takes back each request
//!   for a key that has come, in the clear, and by that the old one knows.
//! - Whoever gives up in between tells the other device itself: matrix-sdk has
//!   nothing left to cancel by then.
//! - matrix-sdk lets any device of the account accept a request. Here only one
//!   that the account's identity signed can: no other has the keys, and
//!   somebody who stole a login could wait for that.
//!
//! The times are matrix-sdk's own, by the client's clock instead of the real
//! one: ten minutes for somebody to accept, and then a minute from one message
//! of the other device to the next.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::lock::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};
use futures::stream::{self, BoxStream};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::to_device::send_event_to_device;
use matrix_sdk::ruma::events::key::verification::cancel::{CancelCode, ToDeviceKeyVerificationCancelEventContent};
use matrix_sdk::ruma::events::key::verification::{ShortAuthenticationString, VerificationMethod};
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedDeviceId, TransactionId};
use matrix_sdk_base::BaseClient;
use matrix_sdk_base::crypto::store::DynCryptoStore;
use matrix_sdk_base::crypto::types::requests::{OutgoingVerificationRequest, ToDeviceRequest};
use matrix_sdk_base::crypto::{
    AcceptSettings, DeviceData, OlmMachine, Sas, SasState, SecretInfo, UserIdentity, UserIdentityData,
    VerificationRequest as Request, VerificationRequestState as RequestState,
};
use matrix_sdk_base::deserialized_responses::ProcessedToDeviceEvent;
use serde_json::Value;
use tokio::sync::watch;
use usir_types::error::codes;
use usir_types::verification::{DeviceVerification, VerificationRequest, VerificationState};
use usir_types::{Clock, DeviceId, ErrorKind, Result, Timestamp, UsirError};

use crate::error::http_error;
use crate::held::HeldIdentities;
use crate::key_rules::vouches_for;
use crate::pause::{self, RotationPause};
use crate::recovery::{Recovery, mismatch, store_error};
use crate::stores::HandedOut;

/// How long a request waits for somebody to accept it.
const TIME_TO_ACCEPT: Duration = Duration::from_secs(600);

/// How long a request waits for that before it goes out again.
const TIME_TO_ASK_AGAIN: Duration = Duration::from_secs(15);

/// How long a device waits for the next message of the other one.
const TIME_TO_ANSWER: Duration = Duration::from_secs(60);

/// How much later than the other keys the backup key may come. The old device
/// sends it with them, if it has it, and nothing says that it does not.
const TIME_FOR_BACKUP_KEY: Duration = Duration::from_secs(10);

/// How many verifications that are over are kept in mind.
const REMEMBERED: usize = 16;

const ENDED: VerificationState = VerificationState::Ended { differed: false };
const DIFFERED: VerificationState = VerificationState::Ended { differed: true };

/// Whether the requests of this device for the account's private keys may go
/// out. matrix-sdk makes them at the end of a verification and sends what the
/// crypto store ([`crate::stores`]) says is not sent yet.
#[derive(Debug, Default)]
pub(crate) struct SecretRequests(AtomicBool);

impl SecretRequests {
    pub(crate) fn may_go(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn let_go(&self, may_go: bool) {
        self.0.store(may_go, Ordering::SeqCst);
    }
}

/// What a verification has in common with whoever asked for it.
struct Shared {
    other: OnceLock<DeviceId>,
    state: watch::Sender<VerificationState>,
}

impl Shared {
    fn state(&self) -> VerificationState {
        *self.state.borrow()
    }

    /// Nothing comes after a final state.
    fn set(&self, state: VerificationState) {
        self.state.send_if_modified(|now| {
            let changes = !now.is_final() && *now != state;
            if changes {
                *now = state;
            }
            changes
        });
    }
}

/// The verification under way.
struct Flow {
    shared: Arc<Shared>,
    side: Side,
    /// It in matrix-sdk. `None` on a new device that could not ask yet
    /// ([`Verifier::ask`]).
    request: Option<Request>,
    /// Once both devices know each other.
    sas: Option<Box<Sas>>,
    /// How the other device has ended it after both had confirmed.
    ended: Option<VerificationState>,
    /// It is over when nothing has come until then. `None` without a clock.
    until: Option<Timestamp>,
}

enum Side {
    /// This device is new, and gets the keys.
    New {
        /// The request as it went out, and when that was last.
        asked: Option<(ToDeviceRequest, Option<Timestamp>)>,
        /// Since when only the backup key is missing.
        almost: Option<Option<Timestamp>>,
    },
    /// This device gives them.
    Old {
        /// The requests of the new one for private keys that are open, by
        /// their IDs.
        open: BTreeSet<String>,
        /// The new one has said of a key that it has it.
        has_some: bool,
    },
}

impl Flow {
    fn new(side: Side, until: Option<Timestamp>) -> Self {
        let shared = Shared {
            other: OnceLock::new(),
            state: watch::Sender::new(VerificationState::Waiting),
        };
        Self {
            shared: Arc::new(shared),
            side,
            request: None,
            sas: None,
            ended: None,
            until,
        }
    }

    /// The ID by which both devices know it.
    fn id(&self) -> Option<&str> {
        Some(self.request.as_ref()?.flow_id().as_str())
    }

    /// Whether whoever holds `shared` asked for it.
    fn is_for(&self, shared: &Arc<Shared>) -> bool {
        Arc::ptr_eq(&self.shared, shared)
    }

    /// Whether both users have confirmed, and only the keys are missing.
    fn is_confirmed(&self) -> bool {
        self.sas.as_ref().is_some_and(|sas| sas.is_done())
    }

    /// Takes note of `event`, which another device of the account has sent.
    fn note(&mut self, event: &Value, now: Option<Timestamp>) {
        let text = |name: &str| event["content"][name].as_str();
        let event_type = event["type"].as_str().unwrap_or_default();
        if event_type.starts_with("m.key.verification.") {
            if self.id().is_none_or(|id| text("transaction_id") != Some(id)) {
                return;
            }
            self.until = now.map(|now| now.saturating_add(TIME_TO_ANSWER));
            if event_type == "m.key.verification.cancel" && self.is_confirmed() {
                self.ended = Some(cancelled(&text("code").unwrap_or_default().into()));
            }
            return;
        }
        let other = self.shared.other.get().map(DeviceId::as_str);
        let Side::Old { open, has_some } = &mut self.side else {
            return;
        };
        if event_type != "m.secret.request" || other.is_none() || text("requesting_device_id") != other {
            return;
        }
        match (text("action"), text("request_id")) {
            (Some("request"), Some(id)) if text("name").is_some_and(|name| name.starts_with("m.cross_signing.")) => {
                open.insert(id.to_owned());
            }
            (Some("request_cancellation"), Some(id)) => *has_some |= open.remove(id),
            _ => {}
        }
    }

    /// Ends it in matrix-sdk. What comes back tells the other device, or while
    /// none has accepted everyone who was asked.
    fn cancel(&self, code: CancelCode) -> Option<OutgoingVerificationRequest> {
        let request = self.request.as_ref()?;
        match &self.sas {
            // That ends the request as well.
            Some(sas) if !sas.is_done() => sas.cancel_with_code(code),
            Some(_) => {
                let other = self.shared.other.get()?;
                let reason = "the keys were not handed over".to_owned();
                let content = ToDeviceKeyVerificationCancelEventContent::new(self.id()?.into(), reason, code);
                let content = Raw::new(&content).ok()?.cast_unchecked();
                let to: OwnedDeviceId = other.as_str().into();
                let message = ToDeviceRequest::new(request.other_user(), to, "m.key.verification.cancel", content);
                Some(message.into())
            }
            None if !request.is_cancelled() && !request.is_done() => request.cancel(),
            None => None,
        }
    }

    /// Sends the request again when nobody has accepted it for a while.
    fn ask_again(&mut self, outbox: &mut Outbox, now: Option<Timestamp>) {
        let waits = |request: &Request| matches!(request.state(), RequestState::Created { .. });
        if !(self.request.as_ref().is_some_and(waits) && outbox.0.is_empty()) {
            return;
        }
        if let Side::New {
            asked: Some((message, sent)),
            ..
        } = &mut self.side
            && let Some((last, now)) = sent.zip(now)
            && last.saturating_add(TIME_TO_ASK_AGAIN) <= now
        {
            *sent = Some(now);
            outbox.0.push_back(ToDeviceRequest {
                txn_id: TransactionId::new(),
                ..message.clone()
            });
        }
    }
}

impl Drop for Flow {
    /// It ends with the client at the latest.
    fn drop(&mut self) {
        self.shared.set(ENDED);
    }
}

/// How a verification ended that was cancelled for `code`.
fn cancelled(code: &CancelCode) -> VerificationState {
    match code {
        CancelCode::MismatchedSas | CancelCode::KeyMismatch | CancelCode::MismatchedCommitment => DIFFERED,
        _ => ENDED,
    }
}

/// What is to be sent to other devices, in this order.
#[derive(Default)]
struct Outbox(VecDeque<ToDeviceRequest>);

impl Outbox {
    fn add(&mut self, messages: impl IntoIterator<Item = OutgoingVerificationRequest>) {
        let to_devices = messages.into_iter().filter_map(|message| match message {
            OutgoingVerificationRequest::ToDevice(message) => Some(message),
            // Only the verification of another account goes through a room.
            OutgoingVerificationRequest::InRoom(_) => None,
        });
        self.0.extend(to_devices);
    }
}

/// What a client knows of verifications. All of it is gone when the app stops.
#[derive(Default)]
struct Steps {
    flow: Option<Flow>,
    outbox: Outbox,
    /// When this device first saw each open request of another one.
    seen: HashMap<String, Option<Timestamp>>,
    /// The last verifications that are over here. matrix-sdk forgets them with
    /// the next sync, and a request that went out again may come after that.
    over: VecDeque<String>,
}

impl Steps {
    fn is_over(&mut self, id: &str) {
        if self.over.iter().any(|over| over == id) {
            return;
        }
        self.over.push_back(id.to_owned());
        if self.over.len() > REMEMBERED {
            self.over.pop_front();
        }
    }
}

/// See [`Verifier::stop`].
pub(crate) struct Stopped<'a>(#[expect(dead_code, reason = "held for its drop")] AsyncMutexGuard<'a, Steps>);

/// The verifications of one client.
pub(crate) struct Verifier {
    pub(crate) client: Client,
    pub(crate) base: BaseClient,
    pub(crate) store: Arc<DynCryptoStore>,
    pub(crate) handed_out: Arc<HandedOut>,
    pub(crate) pause: Arc<RotationPause>,
    pub(crate) held: Arc<HeldIdentities>,
    pub(crate) secret_requests: Arc<SecretRequests>,
    pub(crate) clock: Option<Arc<dyn Clock>>,
    pub(crate) state: State,
}

/// What changes with a [`Verifier`].
#[derive(Default)]
pub(crate) struct State {
    /// Whoever takes a step holds it, also while a message is on its way.
    steps: AsyncMutex<Steps>,
    /// The requests of other devices that this one can answer.
    listed: watch::Sender<Vec<VerificationRequest>>,
}

impl Verifier {
    fn recovery(&self) -> Result<Recovery<'_>> {
        let user = self.client.user_id().ok_or_else(UsirError::no_session)?;
        Ok(Recovery {
            client: &self.client,
            base: &self.base,
            store: self.store.as_ref(),
            handed_out: &self.handed_out,
            pause: &self.pause,
            held: &self.held,
            user: user.to_owned(),
        })
    }

    async fn machine(&self) -> Result<OlmMachine> {
        let machine = self.base.olm_machine().await;
        machine.as_ref().cloned().ok_or_else(UsirError::no_session)
    }

    fn now(&self) -> Option<Timestamp> {
        self.clock.as_ref().map(|clock| clock.now())
    }

    // -- what the app calls --------------------------------------------------

    /// See [`usir_types::CryptoGateway::request_verification`].
    pub(crate) async fn request(self: &Arc<Self>) -> Result<Arc<dyn DeviceVerification>> {
        let mut steps = self.state.steps.lock().await;
        if self.pause.is_paused() {
            return Err(pause::under_way());
        }
        let recovery = self.recovery()?;
        let own = recovery.own_cross_signing().await?;
        if own.master_key.is_none() {
            return Err(not_found("the account has no cross-signing identity"));
        }
        let identity = recovery.current_identity().await?.ok_or_else(mismatch)?;
        if own.has_private_keys {
            return Err(UsirError::invalid_input("this device has the private keys already"));
        }
        let identity = UserIdentityData::Own(identity);
        let devices = self.store.get_user_devices(&recovery.user).await;
        let devices = devices.map_err(|e| store_error("read the account's devices", e))?;
        let this = self.client.device_id();
        let can_give =
            |device: &DeviceData| Some(device.device_id()) != this && vouches_for(&identity, device.as_device_keys());
        if !devices.values().any(can_give) {
            return Err(not_found("no other device of the account can verify this one"));
        }

        self.give_up(&mut steps).await;
        self.forget_secret_requests().await?;
        let steps = &mut *steps;
        // matrix-sdk would end them both.
        for request in self.others_requests().await? {
            steps.outbox.add(request.cancel());
            steps.is_over(request.flow_id().as_str());
        }
        let side = Side::New {
            asked: None,
            almost: None,
        };
        let until = self.now().map(|now| now.saturating_add(TIME_TO_ACCEPT));
        let mut flow = Flow::new(side, until);
        self.ask(&mut flow, &mut steps.outbox).await?;
        let handle = self.handle(steps.flow.insert(flow));
        self.list(steps).await;
        self.send(&mut steps.outbox).await;
        Ok(handle)
    }

    /// See [`usir_types::CryptoGateway::verification_requests`].
    pub(crate) fn requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        follow(self.state.listed.subscribe(), |_| false)
    }

    /// See [`usir_types::CryptoGateway::accept_verification`].
    pub(crate) async fn accept(self: &Arc<Self>, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        let mut steps = self.state.steps.lock().await;
        if self.pause.is_paused() {
            return Err(pause::under_way());
        }
        let open = self.open_requests(&mut steps).await?;
        let request = open.into_iter().find(|request| request.flow_id().as_str() == id);
        let nobody_asks = || not_found("nobody asks for this verification");
        let request = request.ok_or_else(nobody_asks)?;
        let new = request.other_device_id().ok_or_else(nobody_asks)?;
        self.give_up(&mut steps).await;
        let ready = request.accept_with_methods(vec![VerificationMethod::SasV1]);

        let steps = &mut *steps;
        steps.outbox.add(Some(ready.ok_or_else(nobody_asks)?));
        let side = Side::Old {
            open: BTreeSet::new(),
            has_some: false,
        };
        let until = self.now().map(|now| now.saturating_add(TIME_TO_ANSWER));
        let flow = steps.flow.insert(Flow::new(side, until));
        flow.request = Some(request);
        let _ = flow.shared.other.set(DeviceId::new(new.as_str()));
        let handle = self.handle(flow);
        self.list(steps).await;
        self.send(&mut steps.outbox).await;
        Ok(handle)
    }

    /// See [`usir_types::CryptoGateway::decline_verification`].
    pub(crate) async fn decline(&self, id: &str) -> Result<()> {
        let mut steps = self.state.steps.lock().await;
        let open = self.open_requests(&mut steps).await?;
        if let Some(request) = open.iter().find(|request| request.flow_id().as_str() == id) {
            steps.outbox.add(request.cancel());
            steps.is_over(id);
        }
        self.list(&mut steps).await;
        self.send(&mut steps.outbox).await;
        Ok(())
    }

    fn handle(self: &Arc<Self>, flow: &Flow) -> Arc<dyn DeviceVerification> {
        Arc::new(Handle {
            verifier: Arc::downgrade(self),
            shared: Arc::clone(&flow.shared),
        })
    }

    async fn confirm(&self, shared: &Arc<Shared>, same: bool) -> Result<()> {
        let mut steps = self.state.steps.lock().await;
        let flow = steps.flow.as_ref().filter(|flow| flow.is_for(shared));
        let compares = matches!(shared.state(), VerificationState::Compare(_));
        let sas = flow.filter(|_| compares).and_then(|flow| flow.sas.clone());
        let sas = sas.ok_or_else(nothing_to_compare)?;
        if same {
            // The signature is not here: matrix-sdk makes and uploads it once
            // the other device has confirmed as well.
            let (messages, _) = sas.confirm().await.map_err(|e| store_error("confirm the emoji", e))?;
            steps.outbox.add(messages);
            shared.set(VerificationState::WaitingForOther);
        } else {
            steps.outbox.add(sas.cancel_with_code(CancelCode::MismatchedSas));
            self.end(&mut steps, DIFFERED).await;
        }
        self.send(&mut steps.outbox).await;
        Ok(())
    }

    async fn cancel(&self, shared: &Arc<Shared>) {
        let mut steps = self.state.steps.lock().await;
        if steps.flow.as_ref().is_some_and(|flow| flow.is_for(shared)) {
            self.give_up(&mut steps).await;
            self.send(&mut steps.outbox).await;
        }
    }

    /// Ends the verification under way, before something else changes the keys
    /// of this device or pauses it. None begins until the answer is dropped.
    pub(crate) async fn stop(&self) -> Stopped<'_> {
        let mut steps = self.state.steps.lock().await;
        self.give_up(&mut steps).await;
        self.list(&mut steps).await;
        self.send(&mut steps.outbox).await;
        Stopped(steps)
    }

    // -- what a sync brings --------------------------------------------------

    /// Sends what could not be sent before. matrix-sdk sends its own messages
    /// right after a sync, and they come after these.
    pub(crate) async fn send_what_waits(&self) {
        let mut steps = self.state.steps.lock().await;
        self.send(&mut steps.outbox).await;
    }

    /// Goes on after a sync, which brought `events`. What fails is done after
    /// the next one.
    pub(crate) async fn advance(&self, events: &[ProcessedToDeviceEvent]) {
        let mut steps = self.state.steps.lock().await;
        let steps = &mut *steps;
        let events = self.of_own_devices(events);
        if events.iter().any(|event| event["type"] == "m.secret.send")
            && let Ok(recovery) = self.recovery()
        {
            // Also when no verification waits for them any more: the app may
            // have stopped in between.
            let _ = recovery.note_held_identity().await;
        }
        if let Some(flow) = &mut steps.flow {
            let now = self.now();
            for event in &events {
                flow.note(event, now);
            }
            let end = self.go_on(flow, &mut steps.outbox).await.unwrap_or(None);
            let is_late = flow.until.zip(now).is_some_and(|(until, now)| until <= now);
            match end {
                Some(end) => self.end(steps, end).await,
                None if is_late => {
                    steps.outbox.add(flow.cancel(CancelCode::Timeout));
                    self.end(steps, ENDED).await;
                }
                None => flow.ask_again(&mut steps.outbox, now),
            }
        }
        self.list(steps).await;
        self.send(&mut steps.outbox).await;
    }

    /// Those of `events` that have to do with verifications and come from the
    /// account itself, whichever device sent them. The server can make up all
    /// that are not encrypted.
    fn of_own_devices(&self, events: &[ProcessedToDeviceEvent]) -> Vec<Value> {
        let Some(user) = self.client.user_id() else {
            return Vec::new();
        };
        let read = events.iter().filter_map(|event| {
            let (ProcessedToDeviceEvent::PlainText(raw) | ProcessedToDeviceEvent::Decrypted { raw, .. }) = event else {
                return None;
            };
            let event_type = raw.get_field::<String>("type").ok()??;
            let matters = event_type.starts_with("m.key.verification.") || event_type.starts_with("m.secret.");
            matters.then(|| raw.deserialize_as_unchecked::<Value>().ok())?
        });
        read.filter(|event| event["sender"] == user.as_str()).collect()
    }

    /// Does what comes next in `flow`, and answers how it ended, if it did.
    async fn go_on(&self, flow: &mut Flow, outbox: &mut Outbox) -> Result<Option<VerificationState>> {
        if matches!(flow.side, Side::Old { .. }) && !self.holds_the_keys().await? {
            outbox.add(flow.cancel(CancelCode::User));
            return Ok(Some(ENDED));
        }
        if flow.sas.is_none()
            && let Some(end) = self.meet(flow, outbox).await?
        {
            return Ok(Some(end));
        }
        let Some(sas) = &flow.sas else {
            return Ok(None);
        };
        match sas.state() {
            SasState::Started { .. } => {
                let emoji = AcceptSettings::with_allowed_methods(vec![ShortAuthenticationString::Emoji]);
                outbox.add(sas.accept_with_settings(emoji));
            }
            SasState::KeysExchanged { emojis: None, .. } => {
                outbox.add(sas.cancel_with_code(CancelCode::UnknownMethod));
                return Ok(Some(ENDED));
            }
            SasState::KeysExchanged {
                emojis: Some(emoji), ..
            } => {
                flow.shared.set(VerificationState::Compare(emoji.indices));
            }
            SasState::Cancelled(info) => return Ok(Some(cancelled(info.cancel_code()))),
            SasState::Done { .. } => {
                let end = self.hand_over(flow).await?;
                let code = match end {
                    Some(DIFFERED) => Some(CancelCode::KeyMismatch),
                    Some(ENDED) => Some(CancelCode::User),
                    _ => None,
                };
                outbox.add(code.and_then(|code| flow.cancel(code)));
                return Ok(end.or(flow.ended));
            }
            SasState::Created { .. } | SasState::Accepted { .. } | SasState::Confirmed => {}
        }
        Ok(None)
    }

    /// Follows the request of `flow` until both devices know each other.
    async fn meet(&self, flow: &mut Flow, outbox: &mut Outbox) -> Result<Option<VerificationState>> {
        let Some(request) = &flow.request else {
            self.ask(flow, outbox).await?;
            return Ok(None);
        };
        let state = request.state();
        let is_new = matches!(flow.side, Side::New { .. });
        if is_new
            && let RequestState::Ready { other_device_data, .. } | RequestState::Transitioned { other_device_data, .. } =
                &state
        {
            let _ = flow
                .shared
                .other
                .set(DeviceId::new(other_device_data.device_id().as_str()));
            let identity = self.recovery()?.current_identity().await?.map(UserIdentityData::Own);
            if !identity.is_some_and(|identity| vouches_for(&identity, other_device_data.as_device_keys())) {
                outbox.add(request.cancel());
                return Ok(Some(DIFFERED));
            }
        }
        match state {
            RequestState::Ready { .. } if is_new => {
                let started = request.start_sas().await;
                if let Some((sas, start)) = started.map_err(|e| store_error("start the verification", e))? {
                    flow.sas = Some(Box::new(sas));
                    outbox.add(Some(start));
                }
            }
            RequestState::Transitioned { verification, .. } => flow.sas = verification.sas_v1(),
            RequestState::Cancelled(info) => return Ok(Some(cancelled(info.cancel_code()))),
            RequestState::Done => return Ok(Some(ENDED)),
            _ => {}
        }
        Ok(None)
    }

    /// The user has confirmed on both devices. Goes on with the keys, and
    /// answers how it ended, if it did.
    async fn hand_over(&self, flow: &mut Flow) -> Result<Option<VerificationState>> {
        match &mut flow.side {
            // The other device may have ended it after it had sent them.
            Side::New { almost, .. } => self.get_the_keys(almost, flow.ended.is_some()).await,
            Side::Old { open, has_some } => {
                let other = flow.shared.other.get().map(DeviceId::as_str).unwrap_or_default();
                self.give_the_keys(other, *has_some && open.is_empty()).await
            }
        }
    }

    /// `is_all`: nothing more comes from the other device.
    async fn get_the_keys(
        &self,
        almost: &mut Option<Option<Timestamp>>,
        is_all: bool,
    ) -> Result<Option<VerificationState>> {
        let recovery = self.recovery()?;
        // matrix-sdk verifies the identity when the other device has confirmed
        // the master key that the server shows here.
        let public = recovery.own_public_keys().await?;
        if !public.is_some_and(|public| public.is_verified()) {
            return Ok(Some(DIFFERED));
        }
        if recovery.current_identity().await?.is_none() {
            return Ok(Some(ENDED));
        }
        let own = recovery.own_cross_signing().await?;
        if own.device_signed {
            self.secret_requests.let_go(true);
        }
        if !(own.device_signed && own.has_private_keys) {
            return Ok(None);
        }
        let Some(backup) = recovery.current_backup().await? else {
            return Ok(Some(VerificationState::Done));
        };
        let mut backup_key = recovery.held_backup_key(Some(&backup)).await?;
        if backup_key.is_none() {
            recovery.take_sent_backup_key().await?;
            backup_key = recovery.held_backup_key(Some(&backup)).await?;
        }
        if is_all || backup_key.is_some() {
            return Ok(Some(VerificationState::Done));
        }
        let now = self.now();
        let Some(since) = *almost else {
            *almost = Some(now);
            return Ok(None);
        };
        let waited = since.zip(now);
        let is_late = waited.is_none_or(|(since, now)| since.saturating_add(TIME_FOR_BACKUP_KEY) <= now);
        Ok(is_late.then_some(VerificationState::Done))
    }

    /// `has_all`: the device `other` has said so of all keys that it asked
    /// for.
    async fn give_the_keys(&self, other: &str, has_all: bool) -> Result<Option<VerificationState>> {
        let recovery = self.recovery()?;
        let device = || async {
            let device = self.store.get_device(&recovery.user, other.into()).await;
            device.map_err(|e| store_error("read the other device", e))
        };
        match device().await? {
            // matrix-sdk trusts the device whose keys the user has confirmed.
            Some(device) if device.is_locally_trusted() => {}
            Some(_) => return Ok(Some(DIFFERED)),
            None => return Ok(Some(ENDED)),
        }
        if !has_all {
            return Ok(None);
        }
        recovery.fetch_own_identity().await?;
        let identity = recovery.current_identity().await?.map(UserIdentityData::Own);
        let is_signed =
            |(device, identity): (DeviceData, UserIdentityData)| vouches_for(&identity, device.as_device_keys());
        let is_signed = device().await?.zip(identity).is_some_and(is_signed);
        Ok(is_signed.then_some(VerificationState::Done))
    }

    // -- the steps -----------------------------------------------------------

    /// Has matrix-sdk make the request of `flow` and sends it. Not yet while
    /// it still has an earlier one that is not cancelled, for which it would
    /// cancel this one: one that is done goes with the next sync.
    async fn ask(&self, flow: &mut Flow, outbox: &mut Outbox) -> Result<()> {
        let machine = self.machine().await?;
        let earlier = machine.get_verification_requests(machine.user_id());
        if earlier.iter().any(|request| !request.is_cancelled()) {
            return Ok(());
        }
        let own = machine.get_identity(machine.user_id(), None).await;
        let own = own.map_err(|e| store_error("read own identity", e))?;
        let own = own.and_then(UserIdentity::own).ok_or_else(mismatch)?;
        let made = own
            .request_verification_with_methods(vec![VerificationMethod::SasV1])
            .await;
        let (request, message) = made.map_err(|e| store_error("ask for a verification", e))?;
        if let (Side::New { asked, .. }, OutgoingVerificationRequest::ToDevice(message)) = (&mut flow.side, &message) {
            *asked = Some((message.clone(), self.now()));
        }
        flow.request = Some(request);
        outbox.add(Some(message));
        Ok(())
    }

    /// The open requests of other devices, whether this one can answer them or
    /// not.
    async fn others_requests(&self) -> Result<Vec<Request>> {
        let machine = self.machine().await?;
        let requests = machine.get_verification_requests(machine.user_id());
        let open = |request: &Request| matches!(request.state(), RequestState::Requested { .. });
        Ok(requests.into_iter().filter(open).collect())
    }

    /// The requests of other devices that this one can answer. Declines those
    /// that wait too long, are over already, or do not want `m.sas.v1`.
    async fn open_requests(&self, steps: &mut Steps) -> Result<Vec<Request>> {
        let now = self.now();
        let mut open = Vec::new();
        let mut seen = HashMap::new();
        for request in self.others_requests().await? {
            let id = request.flow_id().as_str();
            let since = steps.seen.get(id).copied().unwrap_or(now);
            let is_late = since
                .zip(now)
                .is_some_and(|(since, now)| since.saturating_add(TIME_TO_ACCEPT) <= now);
            let methods = request.their_supported_methods().unwrap_or_default();
            if is_late || steps.over.iter().any(|over| over == id) || !methods.contains(&VerificationMethod::SasV1) {
                steps.outbox.add(request.cancel());
                steps.is_over(id);
                continue;
            }
            seen.insert(id.to_owned(), since);
            open.push(request);
        }
        // Those that came to an end since the last look, whoever ended them.
        for id in std::mem::replace(&mut steps.seen, seen).into_keys() {
            if !steps.seen.contains_key(&id) {
                steps.is_over(&id);
            }
        }
        if !open.is_empty() && (self.pause.is_paused() || !self.holds_the_keys().await?) {
            open.clear();
        }
        Ok(open)
    }

    /// Tells the app of the requests that this device can answer.
    async fn list(&self, steps: &mut Steps) {
        // What cannot be read now is read after the next sync.
        let Ok(open) = self.open_requests(steps).await else {
            return;
        };
        let requests = open.iter().filter_map(|request| match request.state() {
            RequestState::Requested { other_device_data, .. } => Some(VerificationRequest {
                id: request.flow_id().as_str().to_owned(),
                device_id: DeviceId::new(other_device_data.device_id().as_str()),
                display_name: other_device_data.display_name().map(str::to_owned),
            }),
            _ => None,
        });
        let requests: Vec<_> = requests.collect();
        self.state.listed.send_if_modified(|listed| {
            let changes = *listed != requests;
            *listed = requests;
            changes
        });
    }

    /// Whether this device holds the private keys of the account's identity,
    /// as it last fetched that.
    async fn holds_the_keys(&self) -> Result<bool> {
        Ok(self.recovery()?.held_master_key().await?.is_some())
    }

    /// Ends the verification under way, if there is one, on both devices.
    async fn give_up(&self, steps: &mut Steps) {
        if let Some(flow) = &steps.flow {
            steps.outbox.add(flow.cancel(CancelCode::User));
            self.end(steps, ENDED).await;
        }
    }

    /// The verification under way is over.
    async fn end(&self, steps: &mut Steps, end: VerificationState) {
        let Some(flow) = steps.flow.take() else {
            return;
        };
        if let Some(id) = flow.id() {
            steps.is_over(id);
        }
        self.secret_requests.let_go(false);
        if end != VerificationState::Done && matches!(flow.side, Side::New { .. }) {
            // When this fails they stay here, and go before the next one
            // begins.
            let _ = self.forget_secret_requests().await;
        }
        flow.shared.set(end);
    }

    /// Forgets that this device has asked others for private keys: matrix-sdk
    /// takes none that it does not wait for.
    async fn forget_secret_requests(&self) -> Result<()> {
        for name in [
            SecretName::CrossSigningMasterKey,
            SecretName::CrossSigningSelfSigningKey,
            SecretName::CrossSigningUserSigningKey,
            SecretName::RecoveryKey,
        ] {
            let info = SecretInfo::SecretRequest(name);
            let next = || async {
                let asked = self.store.get_secret_request_by_info(&info).await;
                asked.map_err(|e| store_error("read the requests for private keys", e))
            };
            while let Some(asked) = next().await? {
                let gone = self.store.delete_outgoing_secret_requests(&asked.request_id).await;
                gone.map_err(|e| store_error("take back a request for a private key", e))?;
            }
        }
        Ok(())
    }

    /// Sends what is in `outbox`. Stops at a message for which the server
    /// cannot be reached; one that it refuses is dropped.
    async fn send(&self, outbox: &mut Outbox) {
        while let Some(message) = outbox.0.front() {
            let request = send_event_to_device::v3::Request::new_raw(
                message.event_type.clone(),
                message.txn_id.clone(),
                message.messages.clone(),
            );
            let sent = self.client.send(request).await;
            if sent.is_err_and(|e| http_error("send to the other device", &e).is_retryable()) {
                return;
            }
            outbox.0.pop_front();
        }
    }
}

/// The verification `shared` for whoever asked for it.
struct Handle {
    verifier: Weak<Verifier>,
    shared: Arc<Shared>,
}

#[async_trait]
impl DeviceVerification for Handle {
    fn other_device(&self) -> Option<DeviceId> {
        self.shared.other.get().cloned()
    }

    fn state(&self) -> VerificationState {
        self.shared.state()
    }

    fn states(&self) -> BoxStream<'static, VerificationState> {
        follow(self.shared.state.subscribe(), |state| state.is_final())
    }

    async fn confirm(&self, same: bool) -> Result<()> {
        let verifier = self.verifier.upgrade().ok_or_else(nothing_to_compare)?;
        verifier.confirm(&self.shared, same).await
    }

    async fn cancel(&self) -> Result<()> {
        // It has ended with the client.
        if let Some(verifier) = self.verifier.upgrade() {
            verifier.cancel(&self.shared).await;
        }
        Ok(())
    }
}

/// The value now, then the newest on every change. Ends after the last one.
fn follow<T: Clone + Send + Sync + 'static>(
    mut values: watch::Receiver<T>,
    is_last: fn(&T) -> bool,
) -> BoxStream<'static, T> {
    values.mark_changed();
    let values = stream::unfold(Some(values), move |values| async move {
        let mut values = values?;
        values.changed().await.ok()?;
        let value = values.borrow_and_update().clone();
        let rest = (!is_last(&value)).then_some(values);
        Some((value, rest))
    });
    values.fuse().boxed()
}

fn not_found(message: &str) -> UsirError {
    UsirError::new(ErrorKind::NotFound, codes::M_NOT_FOUND, message)
}

fn nothing_to_compare() -> UsirError {
    UsirError::invalid_input("there is nothing to compare")
}
