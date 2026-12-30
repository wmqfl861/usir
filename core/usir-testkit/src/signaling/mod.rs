// SPDX-License-Identifier: AGPL-3.0-only

//! The fake [`Signaling`] (WP5): an in-memory to-device bus between devices.
//!
//! [`FakeSignalingNetwork`] stands for the homeservers' to-device inboxes:
//! every device gets a [`FakeSignaling`] with [`FakeSignalingNetwork::device`],
//! and what one sends reaches the others' subscriptions. Like the real
//! implementation it stamps what it sends, drops what is malformed or not
//! fresh when it arrives, gives nothing to a device when the sender expects
//! another master key than its account's ([`fake_master_key`]), and says
//! which key and which identity a signal is from; unlike it, it does not
//! encrypt.
//!
//! The test controls are what the network, the servers and the phones can do
//! to signaling: delay it, lose some of it, keep a device offline so its
//! messages pile up as on a real server (and arrive, mostly stale, once it is
//! back), set a device's clock off, give an account another identity, and
//! make up a device under the ID of a real one.

use std::collections::{HashMap, VecDeque};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::{Either, select};
use futures::stream::{self, BoxStream, StreamExt};
use tokio::sync::Notify;
use usir_types::matrix::{DeviceTarget, ToDeviceReport, target_account};
use usir_types::signaling::{IncomingSignal, SentSignal, Signal, SignalBody, Signaling, SignalingConfig};
use usir_types::{Clock, DeviceKey, MasterKey, Result, RoomId, Timestamp, UserId};

/// The master key that `user` has on every [`FakeSignalingNetwork`] until
/// [`FakeSignalingNetwork::set_master_key`] gives it another one.
pub fn fake_master_key(user: &UserId) -> MasterKey {
    MasterKey::new(format!("fakemasterkey-{user}"))
}

/// The key that `device` encrypts with on every [`FakeSignalingNetwork`].
pub fn fake_device_key(device: &DeviceTarget) -> DeviceKey {
    DeviceKey::new(format!("fakedevicekey-{}-{}", device.user_id, device.device_id))
}

/// One message sent through a [`FakeSignalingNetwork`], for assertions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentRecord {
    /// The sending device.
    pub from: DeviceTarget,
    /// The target device.
    pub to: DeviceTarget,
    /// The signal, with the times the sender stamped on it.
    pub signal: Signal,
    /// The filter let it through; it was not lost on the way.
    pub passed: bool,
}

type Filter = Arc<dyn Fn(&SentRecord) -> bool + Send + Sync>;

/// The to-device inboxes of a set of devices. Clones share the same
/// network.
#[derive(Clone)]
pub struct FakeSignalingNetwork {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    clock: Arc<dyn Clock>,
    config: SignalingConfig,
    /// Wakes every subscription after a change.
    changed: Notify,
}

struct State {
    devices: HashMap<DeviceTarget, Device>,
    /// The accounts whose master key is not [`fake_master_key`]'s.
    master_keys: HashMap<UserId, MasterKey>,
    delay: Duration,
    filter: Option<Filter>,
    log: Vec<SentRecord>,
}

struct Device {
    online: bool,
    /// Added to the network's clock for this device's stamps and checks.
    clock_offset_ms: i64,
    /// Sent to this device and not arrived yet, oldest first, with the time
    /// they may arrive. Like a server inbox, a later message never
    /// overtakes an earlier one.
    pending: VecDeque<(Timestamp, IncomingSignal)>,
    /// The buffers of the device's live subscriptions.
    subscriptions: Vec<Weak<Mutex<VecDeque<IncomingSignal>>>>,
}

impl Device {
    fn new() -> Self {
        Self {
            online: true,
            clock_offset_ms: 0,
            pending: VecDeque::new(),
            subscriptions: Vec::new(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn shifted(time: Timestamp, offset_ms: i64) -> Timestamp {
    Timestamp::from_millis(time.as_millis().saturating_add(offset_ms))
}

impl FakeSignalingNetwork {
    /// A network on `clock` (use `ManualClock`), with signals stamped and
    /// checked according to `config`.
    pub fn new(clock: Arc<dyn Clock>, config: SignalingConfig) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    devices: HashMap::new(),
                    master_keys: HashMap::new(),
                    delay: Duration::ZERO,
                    filter: None,
                    log: Vec::new(),
                }),
                clock,
                config,
                changed: Notify::new(),
            }),
        }
    }

    /// The signaling of `device`, which joins the network online if it is
    /// new. Messages to devices that never joined fail like messages to
    /// unknown devices.
    pub fn device(&self, device: DeviceTarget) -> FakeSignaling {
        self.shared
            .lock()
            .devices
            .entry(device.clone())
            .or_insert_with(Device::new);
        FakeSignaling {
            network: self.clone(),
            me: device,
        }
    }

    /// Takes `device` offline or brings it back. Messages for an offline
    /// device wait, as on its server, and arrive when it is back, unless
    /// they are stale by then.
    pub fn set_online(&self, device: &DeviceTarget, online: bool) {
        {
            let mut state = self.shared.lock();
            if let Some(entry) = state.devices.get_mut(device) {
                entry.online = online;
            }
            self.shared.deliver(&mut state);
        }
        self.shared.changed.notify_waiters();
    }

    /// The identity of `user` is another one from now on, with the master
    /// key `master_key`, and vouches for all of the account's devices: the
    /// account set up new keys, or its server shows an impostor's.
    pub fn set_master_key(&self, user: &UserId, master_key: MasterKey) {
        self.shared.lock().master_keys.insert(user.clone(), master_key);
    }

    /// Sends `body` to `to` from a device that the server of `claimed` made
    /// up under the account and the ID of `claimed`: with another key, and
    /// no identity vouches for it. Not in [`Self::sent`], as no phone sent
    /// it, and no filter applies.
    pub fn forge(&self, claimed: &DeviceTarget, to: &DeviceTarget, room: &RoomId, body: SignalBody) {
        let shared = &self.shared;
        {
            let mut state = shared.lock();
            let now = shared.clock.now();
            let incoming = IncomingSignal {
                sender: claimed.user_id.clone(),
                sender_device: claimed.device_id.clone(),
                sender_key: DeviceKey::new(format!("made up as {}", fake_device_key(claimed))),
                sender_master_key: None,
                signal: Signal::stamp(room.clone(), now, &shared.config, body),
            };
            if let Some(device) = state.devices.get_mut(to) {
                device.pending.push_back((now, incoming));
            }
            shared.deliver(&mut state);
        }
        shared.changed.notify_waiters();
    }

    /// How long messages sent from now on take to arrive.
    pub fn set_delay(&self, delay: Duration) {
        self.shared.lock().delay = delay;
    }

    /// Sets `device`'s clock `offset_ms` milliseconds ahead of the
    /// network's (behind if negative), for its stamps and freshness checks.
    pub fn set_clock_offset(&self, device: &DeviceTarget, offset_ms: i64) {
        if let Some(entry) = self.shared.lock().devices.get_mut(device) {
            entry.clock_offset_ms = offset_ms;
        }
    }

    /// Loses every message sent from now on for which `filter` returns
    /// false.
    pub fn set_filter(&self, filter: impl Fn(&SentRecord) -> bool + Send + Sync + 'static) {
        self.shared.lock().filter = Some(Arc::new(filter));
    }

    /// Lets every message through again.
    pub fn clear_filter(&self) {
        self.shared.lock().filter = None;
    }

    /// Every message sent so far, in order.
    pub fn sent(&self) -> Vec<SentRecord> {
        self.shared.lock().log.clone()
    }

    /// The configuration of the network.
    pub fn config(&self) -> SignalingConfig {
        self.shared.config
    }
}

impl State {
    /// The master key of `user`.
    fn master_key(&self, user: &UserId) -> MasterKey {
        let changed = self.master_keys.get(user);
        changed.cloned().unwrap_or_else(|| fake_master_key(user))
    }

    /// Whether `target` is a device here whose account has the master key
    /// `signed_by`.
    fn knows(&self, target: &DeviceTarget, signed_by: &MasterKey) -> bool {
        self.master_key(&target.user_id) == *signed_by && self.devices.contains_key(target)
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Moves every message that may arrive now into the subscriptions of
    /// its online device, dropping those that are stale on arrival.
    fn deliver(&self, state: &mut State) {
        let now = self.clock.now();
        for device in state.devices.values_mut() {
            if !device.online {
                continue;
            }
            device.subscriptions.retain(|buffer| buffer.strong_count() > 0);
            let local_now = shifted(now, device.clock_offset_ms);
            while device.pending.front().is_some_and(|(due, _)| *due <= now) {
                let Some((_, mut incoming)) = device.pending.pop_front() else {
                    break;
                };
                let Some(signal) = incoming.signal.arrived(local_now, &self.config) else {
                    continue;
                };
                incoming.signal = signal;
                for buffer in device.subscriptions.iter().filter_map(Weak::upgrade) {
                    lock(&buffer).push_back(incoming.clone());
                }
            }
        }
    }

    /// When the next message for `device` may arrive, if it is online.
    fn next_due(&self, state: &State, device: &DeviceTarget) -> Option<Timestamp> {
        let device = state.devices.get(device)?;
        if !device.online {
            return None;
        }
        device.pending.front().map(|(due, _)| *due)
    }
}

/// The signaling of one device of a [`FakeSignalingNetwork`].
#[derive(Clone)]
pub struct FakeSignaling {
    network: FakeSignalingNetwork,
    me: DeviceTarget,
}

impl FakeSignaling {
    /// The device this signaling belongs to.
    pub fn device(&self) -> &DeviceTarget {
        &self.me
    }

    /// The network.
    pub fn network(&self) -> &FakeSignalingNetwork {
        &self.network
    }
}

#[async_trait]
impl Signaling for FakeSignaling {
    async fn send(
        &self,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        room: &RoomId,
        body: SignalBody,
    ) -> Result<SentSignal> {
        target_account(targets)?;
        let shared = &self.network.shared;
        let signal = {
            let mut state = shared.lock();
            let now = shared.clock.now();
            let offset = state.devices.get(&self.me).map_or(0, |d| d.clock_offset_ms);
            let signal = Signal::stamp(room.clone(), shifted(now, offset), &shared.config, body);
            let mut report = ToDeviceReport::default();
            let due = now.saturating_add(state.delay);
            for target in targets {
                if !state.knows(target, signed_by) {
                    report.failed.push(target.clone());
                    continue;
                }
                let mut record = SentRecord {
                    from: self.me.clone(),
                    to: target.clone(),
                    signal: signal.clone(),
                    passed: true,
                };
                record.passed = state.filter.as_ref().is_none_or(|filter| filter(&record));
                if record.passed {
                    let incoming = IncomingSignal {
                        sender: self.me.user_id.clone(),
                        sender_device: self.me.device_id.clone(),
                        sender_key: fake_device_key(&self.me),
                        sender_master_key: Some(state.master_key(&self.me.user_id)),
                        signal: signal.clone(),
                    };
                    if let Some(device) = state.devices.get_mut(target) {
                        device.pending.push_back((due, incoming));
                    }
                }
                state.log.push(record);
            }
            shared.deliver(&mut state);
            SentSignal { signal, report }
        };
        shared.changed.notify_waiters();
        Ok(signal)
    }

    fn subscribe(&self) -> BoxStream<'static, IncomingSignal> {
        let buffer = Arc::new(Mutex::new(VecDeque::new()));
        {
            let shared = &self.network.shared;
            let mut state = shared.lock();
            // What may arrive already arrives before this subscription
            // exists: it only gets signals that arrive from now on.
            shared.deliver(&mut state);
            if let Some(device) = state.devices.get_mut(&self.me) {
                device.subscriptions.push(Arc::downgrade(&buffer));
            }
        }
        let start = (self.network.shared.clone(), self.me.clone(), buffer);
        stream::unfold(start, |(shared, me, buffer)| async move {
            loop {
                // Register for wake-ups before looking, so none is missed.
                let mut changed = pin!(shared.changed.notified());
                changed.as_mut().enable();
                let wait = {
                    let mut state = shared.lock();
                    shared.deliver(&mut state);
                    if let Some(incoming) = lock(&buffer).pop_front() {
                        return Some((incoming, (shared.clone(), me, buffer.clone())));
                    }
                    shared
                        .next_due(&state, &me)
                        .map(|due| due.saturating_duration_since(shared.clock.now()))
                };
                match wait {
                    Some(delay) => {
                        let sleep = shared.clock.sleep(delay);
                        match select(pin!(sleep), changed).await {
                            Either::Left(_) | Either::Right(_) => {}
                        }
                    }
                    None => changed.await,
                }
            }
        })
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;
    use usir_types::signaling::{HandshakeNonce, SessionDescription, SessionId};
    use usir_types::{DeviceId, ErrorKind};

    use super::*;
    use crate::clock::ManualClock;
    use crate::platform::SeededRng;

    fn target(user: &str, device: &str) -> DeviceTarget {
        DeviceTarget {
            user_id: UserId::new(format!("@{user}:hs1.usir.test")),
            device_id: DeviceId::new(device),
        }
    }

    fn room() -> RoomId {
        RoomId::new("!dm:hs1.usir.test")
    }

    fn key_of(phone: &FakeSignaling) -> MasterKey {
        fake_master_key(&phone.device().user_id)
    }

    fn offer(clock: &ManualClock) -> SignalBody {
        let rng = SeededRng::new(7);
        SignalBody::Offer(SessionDescription {
            session_id: SessionId::generate(clock.now(), &rng),
            sdp: "v=0".into(),
            nonce: HandshakeNonce::generate(&rng),
            relay_only: false,
        })
    }

    struct Setup {
        clock: ManualClock,
        network: FakeSignalingNetwork,
        alice: FakeSignaling,
        bob: FakeSignaling,
    }

    fn setup() -> Setup {
        let clock = ManualClock::default();
        let network = FakeSignalingNetwork::new(Arc::new(clock.clone()), SignalingConfig::default());
        let alice = network.device(target("alice", "A1"));
        let bob = network.device(target("bob", "B1"));
        Setup {
            clock,
            network,
            alice,
            bob,
        }
    }

    /// A phone that a server makes up under the ID of another one has its
    /// own key, and no identity vouches for it.
    #[tokio::test]
    async fn a_made_up_phone_shows() {
        let s = setup();
        let mut inbox = s.bob.subscribe();
        let bob = s.bob.device().clone();
        s.network.forge(s.alice.device(), &bob, &room(), SignalBody::Watch);
        s.alice
            .send(&[bob], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        let forged = inbox.next().now_or_never().flatten().expect("the forged one");
        let real = inbox.next().now_or_never().flatten().expect("the real one");
        assert_eq!(forged.sender_target(), real.sender_target());
        assert_eq!(forged.signal, real.signal);
        assert_ne!(forged.sender_key, real.sender_key);
        assert_eq!(real.sender_key, fake_device_key(s.alice.device()));
        assert!(real.is_signed_by(&key_of(&s.alice)));
        assert!(!forged.is_signed_by(&key_of(&s.alice)));
        assert_eq!(s.network.sent().len(), 1, "no phone sent the forged one");
    }

    #[tokio::test]
    async fn delivers_stamped_signals_to_every_subscription() {
        let s = setup();
        let mut first = s.bob.subscribe();
        let mut second = s.bob.subscribe();
        let sent = s
            .alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), offer(&s.clock))
            .await
            .unwrap();
        assert!(sent.report.failed.is_empty());
        assert_eq!(sent.signal.sent, s.clock.now());
        assert_eq!(sent.signal.expires, s.clock.now() + Duration::from_secs(10));
        for subscription in [&mut first, &mut second] {
            let incoming = subscription.next().await.unwrap();
            assert_eq!(incoming.sender_target(), *s.alice.device());
            assert_eq!(incoming.signal, sent.signal);
        }
        assert_eq!(s.network.sent().len(), 1);
    }

    #[tokio::test]
    async fn a_subscription_only_gets_what_arrives_after_it() {
        let s = setup();
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        let mut late = s.bob.subscribe();
        assert!(late.next().now_or_never().is_none());
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Online)
            .await
            .unwrap();
        assert_eq!(late.next().await.unwrap().signal.body, SignalBody::Online);
    }

    #[tokio::test]
    async fn unknown_devices_fail() {
        let s = setup();
        let mut bob = s.bob.subscribe();
        let unknown = target("bob", "B2");
        let targets = [unknown.clone(), s.bob.device().clone()];
        let sent = s
            .alice
            .send(&targets, &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        assert_eq!(sent.report.failed, vec![unknown]);
        assert_eq!(bob.next().await.unwrap().signal, sent.signal);
        let two_accounts = [s.bob.device().clone(), s.alice.device().clone()];
        let err = s
            .alice
            .send(&two_accounts, &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn accounts_with_another_master_key_get_nothing() {
        let s = setup();
        let mut bob = s.bob.subscribe();
        let new_key = MasterKey::new("fakemasterkey-another");
        s.network.set_master_key(&s.bob.device().user_id, new_key.clone());
        for (signed_by, failed) in [(key_of(&s.bob), true), (new_key, false)] {
            let sent = s
                .alice
                .send(&[s.bob.device().clone()], &signed_by, &room(), SignalBody::Watch)
                .await
                .unwrap();
            assert_eq!(sent.report.failed.contains(s.bob.device()), failed);
            assert_eq!(bob.next().now_or_never().is_none(), failed);
        }
        assert_eq!(s.network.sent().len(), 1, "what nobody gets is not in the log");
    }

    #[tokio::test]
    async fn delay_runs_on_the_clock() {
        let s = setup();
        s.network.set_delay(Duration::from_millis(400));
        let mut bob = s.bob.subscribe();
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        let mut next = bob.next();
        assert!((&mut next).now_or_never().is_none());
        s.clock.advance(Duration::from_millis(399));
        assert!((&mut next).now_or_never().is_none());
        s.clock.advance(Duration::from_millis(1));
        assert_eq!(next.await.unwrap().signal.body, SignalBody::Watch);
    }

    #[tokio::test]
    async fn offline_devices_get_what_is_still_fresh_when_back() {
        let s = setup();
        let mut bob = s.bob.subscribe();
        s.network.set_online(s.bob.device(), false);
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), offer(&s.clock))
            .await
            .unwrap();
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        s.clock.advance(Duration::from_secs(60));
        assert!(bob.next().now_or_never().is_none());
        s.network.set_online(s.bob.device(), true);
        // The offer piled up for a minute and is dropped; the watch is
        // valid for a day and arrives.
        assert_eq!(bob.next().await.unwrap().signal.body, SignalBody::Watch);
        assert!(bob.next().now_or_never().is_none());
    }

    #[tokio::test]
    async fn freshness_uses_the_receivers_clock() {
        let s = setup();
        let mut bob = s.bob.subscribe();
        // Alice's clock is 41 s behind: her offer has expired by the time
        // it arrives, by more than the 30 s tolerance.
        s.network.set_clock_offset(s.alice.device(), -41_000);
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), offer(&s.clock))
            .await
            .unwrap();
        assert!(bob.next().now_or_never().is_none());
        // 20 s behind is within the tolerance.
        s.network.set_clock_offset(s.alice.device(), -20_000);
        let sent = s
            .alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), offer(&s.clock))
            .await
            .unwrap();
        assert_eq!(sent.signal.sent, s.clock.now() - Duration::from_secs(20));
        assert_eq!(bob.next().await.unwrap().signal, sent.signal);
    }

    #[tokio::test]
    async fn the_filter_loses_messages() {
        let s = setup();
        let mut bob = s.bob.subscribe();
        s.network
            .set_filter(|record| !matches!(record.signal.body, SignalBody::Watch));
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Online)
            .await
            .unwrap();
        assert_eq!(bob.next().await.unwrap().signal.body, SignalBody::Online);
        let passed: Vec<bool> = s.network.sent().iter().map(|r| r.passed).collect();
        assert_eq!(passed, [false, true]);
        s.network.clear_filter();
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        assert_eq!(bob.next().await.unwrap().signal.body, SignalBody::Watch);
    }

    #[tokio::test]
    async fn order_is_kept() {
        let s = setup();
        let mut bob = s.bob.subscribe();
        s.network.set_delay(Duration::from_secs(1));
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Watch)
            .await
            .unwrap();
        s.network.set_delay(Duration::ZERO);
        s.alice
            .send(&[s.bob.device().clone()], &key_of(&s.bob), &room(), SignalBody::Online)
            .await
            .unwrap();
        assert!(bob.next().now_or_never().is_none(), "the second waits for the first");
        s.clock.advance(Duration::from_secs(1));
        assert_eq!(bob.next().await.unwrap().signal.body, SignalBody::Watch);
        assert_eq!(bob.next().await.unwrap().signal.body, SignalBody::Online);
    }
}
