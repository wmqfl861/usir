// SPDX-License-Identifier: AGPL-3.0-only

//! The verification of a new device of the account
//! ([`usir_types::verification`]) in the fake.
//!
//! The steps are those of the real client with fewer messages: the new device
//! asks, an old one accepts, each sends its key, the user confirms on both,
//! and the old one signs the new one and sends it the private keys. The emoji
//! are made of the keys of both devices as each of them has them. What a
//! device sends waits at the server for the next sync of the other one; what a
//! device knows of a verification is in memory, as in the real client, and
//! gone when the app stops.
//!
//! The times are those of the real client, by the clock of the server: ten
//! minutes for somebody to accept, and then a minute from one message of the
//! other device to the next. The user's own answer does not count as one.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::{self, BoxStream};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use usir_types::verification::{DeviceVerification, Emoji, VerificationRequest, VerificationState};
use usir_types::{DeviceId, Result, Timestamp, UserId, UsirError};

use super::secrets::GivenKeys;
use super::{FakeMatrixClient, Server, not_found};

/// How long a request waits for somebody to accept it.
const TIME_TO_ACCEPT: Duration = Duration::from_secs(600);

/// How long a device waits for the next message of the other one.
const TIME_TO_ANSWER: Duration = Duration::from_secs(60);

/// What one device of an account tells another about a verification.
pub(super) struct Message {
    /// The verification, as the new device named it.
    flow: String,
    from: DeviceId,
    step: Step,
}

enum Step {
    /// The new device asks.
    Request {
        sent: Timestamp,
    },
    /// The old device accepts.
    Ready,
    /// The key of the device that sends this.
    Key([u8; 32]),
    /// The user has said there that the emoji are the same.
    Same,
    /// What the old device gives the new one.
    Keys(GivenKeys),
    Cancel {
        differed: bool,
    },
}

/// A request that another device made.
struct Asked {
    request: VerificationRequest,
    sent: Timestamp,
}

/// The verification of this device that is under way, or was the last.
struct Flow {
    shared: Arc<Shared>,
    /// This device is the old one, which gives the keys.
    gives: bool,
    /// The devices that the new one has asked.
    asked: Vec<DeviceId>,
    /// It is over when nothing has come until then.
    until: Timestamp,
    /// The key of the other device, once that has come.
    other_key: Option<[u8; 32]>,
    /// The user has said here, and there, that the emoji are the same.
    same: (bool, bool),
}

/// What the verification has in common with whoever asked for it.
struct Shared {
    id: String,
    other: OnceLock<DeviceId>,
    state: watch::Sender<VerificationState>,
}

impl Shared {
    fn state(&self) -> VerificationState {
        *self.state.borrow()
    }

    fn set(&self, state: VerificationState) {
        self.state.send_if_modified(|now| {
            let differs = *now != state;
            *now = state;
            differs
        });
    }
}

/// The verifications of one client.
#[derive(Default)]
pub(super) struct Verifications {
    flow: Option<Flow>,
    /// The requests that have come and are open, listed or not.
    asked: Vec<Asked>,
    /// Those that the client lists.
    listed: watch::Sender<Vec<VerificationRequest>>,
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

/// Seven emoji made of the verification and the keys of both devices.
fn emoji(flow: &str, new: &[u8; 32], old: &[u8; 32]) -> Emoji {
    let digest = Sha256::new()
        .chain_update(flow.as_bytes())
        .chain_update(new)
        .chain_update(old)
        .finalize();
    std::array::from_fn(|n| digest[n] % 64)
}

impl Server {
    /// `from` sends `step` to `to`, another device of `user`.
    fn tell(&mut self, user: &UserId, from: &DeviceId, to: &DeviceId, flow: &str, step: Step) {
        let account = self.accounts.get_mut(user);
        if let Some(device) = account.and_then(|account| account.devices.get_mut(to)) {
            device.verifications.push(Message {
                flow: flow.to_owned(),
                from: from.clone(),
                step,
            });
        }
    }

    /// The other devices of the account that its identity has signed.
    fn other_signed_devices(&self, (user, me): &(UserId, DeviceId)) -> Vec<DeviceId> {
        let account = self.accounts.get(user);
        let devices = account.into_iter().flat_map(|account| account.devices.keys());
        devices
            .filter(|device| *device != me && self.cross_signed(user, device))
            .cloned()
            .collect()
    }
}

impl Flow {
    fn new(id: String, gives: bool, asked: Vec<DeviceId>, until: Timestamp) -> Self {
        let shared = Shared {
            id,
            other: OnceLock::new(),
            state: watch::Sender::new(VerificationState::Waiting),
        };
        Self {
            shared: Arc::new(shared),
            gives,
            asked,
            until,
            other_key: None,
            same: (false, false),
        }
    }

    fn is_over(&self) -> bool {
        self.shared.state().is_final()
    }

    /// Tells the other device, or everyone who was asked while none has
    /// accepted yet.
    fn cancel(&self, server: &mut Server, (user, me): &(UserId, DeviceId), differed: bool) {
        let others = match self.shared.other.get() {
            Some(other) => std::slice::from_ref(other),
            None => &self.asked,
        };
        for other in others {
            server.tell(user, me, other, &self.shared.id, Step::Cancel { differed });
        }
        self.shared.set(VerificationState::Ended { differed });
    }

    /// Takes the next message of the other device.
    fn take(&mut self, server: &mut Server, me: &(UserId, DeviceId), from: &DeviceId, step: Step) {
        let id = self.shared.id.clone();
        let now = server.clock.now();
        let own_key = server
            .device_mut(me)
            .map(|device| device.public_key)
            .unwrap_or_default();
        match step {
            Step::Cancel { differed } => return self.shared.set(VerificationState::Ended { differed }),
            Step::Ready if !self.gives && self.shared.other.get().is_none() => {
                let _ = self.shared.other.set(from.clone());
                for other in self.asked.iter().filter(|asked| *asked != from) {
                    server.tell(&me.0, &me.1, other, &id, Step::Cancel { differed: false });
                }
                server.tell(&me.0, &me.1, from, &id, Step::Key(own_key));
            }
            Step::Key(key) if self.other_key.is_none() => {
                self.other_key = Some(key);
                let (new, old) = if self.gives {
                    server.tell(&me.0, &me.1, from, &id, Step::Key(own_key));
                    (key, own_key)
                } else {
                    (own_key, key)
                };
                self.shared.set(VerificationState::Compare(emoji(&id, &new, &old)));
            }
            Step::Same if self.other_key.is_some() => {
                self.same.1 = true;
                self.give(server, me);
            }
            Step::Keys(keys) if self.same.0 => match server.take_given_keys(&me.0, &me.1, &keys) {
                Ok(()) => self.shared.set(VerificationState::Done),
                Err(_) => self.cancel(server, me, false),
            },
            // As the real client: what makes no sense is passed over.
            _ => return,
        }
        self.until = now.saturating_add(TIME_TO_ANSWER);
    }

    /// The old device signs the new one and gives it the keys, once the user
    /// has said on both that the emoji are the same.
    fn give(&self, server: &mut Server, me: &(UserId, DeviceId)) {
        let (true, (true, true), Some(other)) = (self.gives, self.same, self.shared.other.get()) else {
            return;
        };
        let keys = server.keys_to_give(&me.0, &me.1);
        let new = server.device_mut(&(me.0.clone(), other.clone()));
        let (Some(keys), Some(new)) = (keys, new) else {
            return self.cancel(server, me, false);
        };
        new.signed = true;
        server.tell(&me.0, &me.1, other, &self.shared.id, Step::Keys(keys));
        self.shared.set(VerificationState::Done);
    }
}

impl Verifications {
    /// Lists the requests that this device can answer.
    fn list(&self, server: &Server, me: &(UserId, DeviceId)) {
        let can_give = server.keys_to_give(&me.0, &me.1).is_some();
        let asked = self.asked.iter().filter(|_| can_give);
        let requests: Vec<_> = asked.map(|asked| asked.request.clone()).collect();
        self.listed.send_if_modified(|listed| {
            let differs = *listed != requests;
            *listed = requests;
            differs
        });
    }

    /// Ends what is under way, before the keys of this device change by
    /// other means, or because it is paused.
    pub(super) fn give_up(&mut self, server: &mut Server, me: &(UserId, DeviceId)) {
        if let Some(flow) = self.flow.take_if(|flow| !flow.is_over()) {
            flow.cancel(server, me, false);
        }
        self.list(server, me);
    }

    /// `from` asks to be verified. As in the real client, two verifications at
    /// a time are none.
    fn take_request(
        &mut self,
        server: &mut Server,
        me: &(UserId, DeviceId),
        id: String,
        from: DeviceId,
        sent: Timestamp,
    ) {
        let is_busy = !self.asked.is_empty() || self.flow.as_ref().is_some_and(|flow| !flow.is_over());
        let account = server.accounts.get(&me.0);
        let device = account.and_then(|account| account.devices.get(&from));
        let request = VerificationRequest {
            id,
            display_name: device.and_then(|device| device.name.clone()),
            device_id: from,
        };
        self.asked.push(Asked { request, sent });
        if is_busy {
            for Asked { request, .. } in self.asked.drain(..) {
                let cancel = Step::Cancel { differed: false };
                server.tell(&me.0, &me.1, &request.device_id, &request.id, cancel);
            }
            self.give_up(server, me);
        }
    }

    /// Takes what has come with a sync, and ends what takes too long.
    pub(super) fn sync(&mut self, server: &mut Server, me: &(UserId, DeviceId)) {
        let messages = server
            .device_mut(me)
            .map(|device| std::mem::take(&mut device.verifications));
        for Message { flow, from, step } in messages.unwrap_or_default() {
            match (step, &mut self.flow) {
                (Step::Request { sent }, _) => self.take_request(server, me, flow, from, sent),
                (step, Some(current)) if current.shared.id == flow && !current.is_over() => {
                    current.take(server, me, &from, step);
                }
                (Step::Cancel { .. }, _) => self.asked.retain(|asked| asked.request.id != flow),
                _ => {}
            }
        }
        let now = server.clock.now();
        self.asked
            .retain(|asked| now < asked.sent.saturating_add(TIME_TO_ACCEPT));
        if let Some(flow) = self.flow.take_if(|flow| flow.until <= now && !flow.is_over()) {
            flow.cancel(server, me, false);
        }
        self.list(server, me);
    }
}

/// The verification `shared` for whoever asked for it.
struct FakeVerification {
    client: FakeMatrixClient,
    shared: Arc<Shared>,
}

impl FakeMatrixClient {
    /// This device begins `flow`, in place of the one that is under way.
    fn verify(&self, server: &mut Server, me: &(UserId, DeviceId), flow: Flow) -> Arc<dyn DeviceVerification> {
        let shared = Arc::clone(&flow.shared);
        let mut state = self.lock();
        state.verifications.give_up(server, me);
        state.verifications.flow = Some(flow);
        Arc::new(FakeVerification {
            client: self.clone(),
            shared,
        })
    }

    pub(super) fn request_verification_now(&self) -> Result<Arc<dyn DeviceVerification>> {
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.check_lacks_keys(&me.0, &me.1)?;
        let others = server.other_signed_devices(&me);
        if others.is_empty() {
            return Err(not_found("no other device of the account can verify this one"));
        }
        let (id, sent) = (format!("fakeverification{}", server.next()), server.clock.now());
        let flow = Flow::new(id.clone(), false, others.clone(), sent.saturating_add(TIME_TO_ACCEPT));
        let verification = self.verify(&mut server, &me, flow);
        for other in others {
            server.tell(&me.0, &me.1, &other, &id, Step::Request { sent });
        }
        Ok(verification)
    }

    pub(super) fn listed_verification_requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        follow(self.lock().verifications.listed.subscribe(), |_| false)
    }

    /// Takes the request out of the list, if it is there.
    fn answer_request(&self, server: &Server, me: &(UserId, DeviceId), id: &str) -> Option<VerificationRequest> {
        let mut state = self.lock();
        let verifications = &mut state.verifications;
        verifications.list(server, me);
        let listed = verifications.listed.borrow().iter().any(|request| request.id == id);
        let position = verifications.asked.iter().position(|asked| asked.request.id == id)?;
        let answered = listed.then(|| verifications.asked.remove(position).request);
        verifications.list(server, me);
        answered
    }

    pub(super) fn accept_verification_now(&self, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.check_not_paused(&me.0, &me.1)?;
        let request = self.answer_request(&server, &me, id);
        let request = request.ok_or_else(|| not_found("nobody asks for this verification"))?;
        let until = server.clock.now().saturating_add(TIME_TO_ANSWER);
        let flow = Flow::new(request.id, true, Vec::new(), until);
        let _ = flow.shared.other.set(request.device_id.clone());
        let verification = self.verify(&mut server, &me, flow);
        server.tell(&me.0, &me.1, &request.device_id, id, Step::Ready);
        Ok(verification)
    }

    pub(super) fn decline_verification_now(&self, id: &str) -> Result<()> {
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        if let Some(request) = self.answer_request(&server, &me, id) {
            let declined = Step::Cancel { differed: false };
            server.tell(&me.0, &me.1, &request.device_id, id, declined);
        }
        Ok(())
    }
}

#[async_trait]
impl DeviceVerification for FakeVerification {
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
        let mut server = self.client.server.lock();
        let me = self.client.me(&server)?;
        let mut state = self.client.lock();
        let flow = state.verifications.flow.as_mut();
        let compares = matches!(self.shared.state(), VerificationState::Compare(_));
        let Some(flow) = flow.filter(|flow| compares && Arc::ptr_eq(&flow.shared, &self.shared)) else {
            return Err(UsirError::invalid_input("there is nothing to compare"));
        };
        let other = self.shared.other.get().filter(|_| same);
        let Some(other) = other else {
            flow.cancel(&mut server, &me, true);
            return Ok(());
        };
        server.tell(&me.0, &me.1, other, &self.shared.id, Step::Same);
        flow.same.0 = true;
        self.shared.set(VerificationState::WaitingForOther);
        flow.give(&mut server, &me);
        Ok(())
    }

    async fn cancel(&self) -> Result<()> {
        let mut server = self.client.server.lock();
        let me = self.client.me(&server)?;
        let mut state = self.client.lock();
        let flow = state.verifications.flow.as_ref();
        if flow.is_some_and(|flow| Arc::ptr_eq(&flow.shared, &self.shared)) {
            state.verifications.give_up(&mut server, &me);
        }
        Ok(())
    }
}
