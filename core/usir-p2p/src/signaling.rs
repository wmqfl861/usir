// SPDX-License-Identifier: AGPL-3.0-only

//! [`Signaling`] over encrypted to-device messages (C4, third group).

use std::sync::Arc;

use async_trait::async_trait;
use futures::future;
use futures::stream::{BoxStream, StreamExt};
use usir_types::matrix::{DeviceTarget, SyncItem, ToDeviceEvent};
use usir_types::signaling::{IncomingSignal, SentSignal, Signal, SignalBody, Signaling, SignalingConfig};
use usir_types::{Clock, MasterKey, MatrixGateway, Moment, Result, RoomId, ServerTime};

/// Signaling through the logged-in device's [`MatrixGateway`].
///
/// Sending stamps the signal with the clocks and sends it as an encrypted
/// to-device message. [`Signaling::subscribe`] reads the to-device messages
/// of the syncs someone else runs, and passes on only the signals that are
/// well-formed, came from a known device and are still fresh by the clocks.
pub struct MatrixSignaling {
    matrix: Arc<dyn MatrixGateway>,
    clocks: Clocks,
    config: SignalingConfig,
}

/// Those that a phone goes by.
#[derive(Clone)]
struct Clocks {
    phone: Arc<dyn Clock>,
    server: ServerTime,
}

impl Clocks {
    fn now(&self) -> Moment {
        Moment {
            phone: self.phone.now(),
            server: (self.server)(),
        }
    }
}

impl MatrixSignaling {
    /// Signaling of the device logged in on `matrix`, by its own `clock`.
    pub fn new(matrix: Arc<dyn MatrixGateway>, clock: Arc<dyn Clock>, config: SignalingConfig) -> Self {
        let clocks = Clocks {
            phone: clock,
            server: Arc::new(|| None),
        };
        Self { matrix, clocks, config }
    }

    /// The same, but it also goes by the clock of the account's server.
    pub fn with_server_time(self, server: ServerTime) -> Self {
        let clocks = Clocks { server, ..self.clocks };
        Self { clocks, ..self }
    }

    /// The configuration it stamps and checks with.
    pub fn config(&self) -> SignalingConfig {
        self.config
    }
}

#[async_trait]
impl Signaling for MatrixSignaling {
    async fn send(
        &self,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        room: &RoomId,
        body: SignalBody,
    ) -> Result<SentSignal> {
        let signal = Signal::stamp(room.clone(), self.clocks.now(), &self.config, body);
        let report = self
            .matrix
            .send_to_device(signal.event_type(), targets, signed_by, signal.to_content())
            .await?;
        Ok(SentSignal { signal, report })
    }

    fn subscribe(&self) -> BoxStream<'static, IncomingSignal> {
        let clocks = self.clocks.clone();
        let config = self.config;
        self.matrix
            .subscribe()
            .filter_map(move |item| {
                let incoming = match item {
                    SyncItem::ToDevice(event) => incoming(event, clocks.now(), &config),
                    _ => None,
                };
                future::ready(incoming)
            })
            .boxed()
    }
}

/// The signal in a to-device message, if it is one that may be passed on.
fn incoming(event: ToDeviceEvent, now: Moment, config: &SignalingConfig) -> Option<IncomingSignal> {
    // Malformed signals are dropped without a trace: their content may hold
    // addresses, which never go into logs.
    let signal = Signal::from_content(&event.event_type, &event.content).ok()??;
    let sender_device = event.sender_device?;
    let sender_key = event.sender_key?;
    Some(IncomingSignal {
        sender: event.sender,
        sender_device,
        sender_key,
        sender_master_key: event.sender_master_key,
        signal: signal.arrived(now, config)?,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures::FutureExt;
    use serde_json::json;
    use usir_testkit::clock::{ManualClock, PhoneClock};
    use usir_testkit::matrix::FakeMatrixHarness;
    use usir_testkit::matrix::conformance::{MatrixHarness, TestAccount};
    use usir_testkit::platform::SeededRng;
    use usir_testkit::transport::FakeP2p;
    use usir_types::signaling::{Bye, ByeReason, HandshakeNonce, SessionDescription, SessionId, event_types};
    use usir_types::transport::{ConnectRequest, Connector};

    use super::*;

    fn target(account: &TestAccount) -> DeviceTarget {
        DeviceTarget {
            user_id: account.user_id.clone(),
            device_id: account.device_id(),
        }
    }

    /// The master key by which the other side registered `phone`'s account.
    async fn key_of(phone: &Phone) -> MasterKey {
        let own = phone.account.crypto.own_cross_signing().await.expect("own keys");
        own.master_key.expect("the account has cross-signing")
    }

    struct Phone {
        account: TestAccount,
        signaling: MatrixSignaling,
    }

    async fn phone(harness: &FakeMatrixHarness, clock: &ManualClock, cross_signed: bool) -> Phone {
        let account = harness.new_account().await;
        if cross_signed {
            account.crypto.bootstrap_cross_signing().await.expect("cross-signing");
        }
        let signaling = MatrixSignaling::new(
            account.matrix.clone(),
            Arc::new(clock.clone()),
            SignalingConfig::default(),
        );
        Phone { account, signaling }
    }

    fn room() -> RoomId {
        RoomId::new("!dm:hs1.usir.test")
    }

    fn offer(clock: &ManualClock, rng: &SeededRng) -> SignalBody {
        SignalBody::Offer(SessionDescription {
            session_id: SessionId::generate(clock.now(), rng),
            sdp: "v=0\r\n".to_owned(),
            nonce: HandshakeNonce::generate(rng),
            relay_only: true,
        })
    }

    async fn sync(phone: &Phone) {
        phone.account.matrix.sync_once(Duration::ZERO).await.expect("sync");
    }

    #[tokio::test]
    async fn signals_arrive_as_they_were_sent() {
        let harness = FakeMatrixHarness::new();
        let clock = ManualClock::default();
        let rng = SeededRng::new(3);
        let alice = phone(&harness, &clock, true).await;
        let bob = phone(&harness, &clock, true).await;
        let mut alice_inbox = alice.signaling.subscribe();
        let mut bob_inbox = bob.signaling.subscribe();

        let sent = alice
            .signaling
            .send(
                &[target(&bob.account)],
                &key_of(&bob).await,
                &room(),
                offer(&clock, &rng),
            )
            .await
            .unwrap();
        assert!(sent.report.failed.is_empty());
        assert_eq!(sent.signal.sent, clock.now());
        assert!(bob_inbox.next().now_or_never().is_none(), "arrives with the next sync");
        sync(&bob).await;
        let got = bob_inbox.next().now_or_never().flatten().expect("the offer arrived");
        assert_eq!(got.sender, alice.account.user_id);
        assert_eq!(got.sender_device, alice.account.device_id());
        assert_eq!(got.signal, sent.signal);
        // Bob's phone does not know alice's identity yet. The key tells her
        // phone from one made up under its ID.
        let devices = bob.account.matrix.devices(&alice.account.user_id).await.unwrap();
        assert_eq!(devices[0].key.as_ref(), Some(&got.sender_key));
        assert_eq!(devices[0].signed_by, Some(key_of(&alice).await));

        let SignalBody::Offer(description) = &got.signal.body else {
            unreachable!("sent an offer");
        };
        let bye = SignalBody::Bye(Bye {
            session_id: description.session_id.clone(),
            reason: ByeReason::CANCELLED,
        });
        let sent = bob
            .signaling
            .send(&[got.sender_target()], &key_of(&alice).await, &room(), bye)
            .await
            .unwrap();
        sync(&alice).await;
        let got = alice_inbox.next().now_or_never().flatten().expect("the bye arrived");
        assert_eq!(got.signal, sent.signal);
        assert!(
            got.is_signed_by(&key_of(&bob).await),
            "who got a signal from alice is known to her"
        );
    }

    /// The server makes up a phone under the ID of alice's: its signals say
    /// that no identity vouches for it, and they name another key.
    #[tokio::test]
    async fn a_made_up_phone_is_told_from_the_real_one() {
        let harness = FakeMatrixHarness::new();
        let clock = ManualClock::default();
        let alice = phone(&harness, &clock, true).await;
        let bob = phone(&harness, &clock, true).await;
        let registered = key_of(&alice).await;
        let known = bob.account.matrix.devices(&alice.account.user_id).await.unwrap();
        let mut inbox = bob.signaling.subscribe();
        let config = SignalingConfig::default();
        let watch = Signal::stamp(room(), clock.now(), &config, SignalBody::Watch);
        harness
            .server()
            .forge_to_device(
                &target(&alice.account),
                &target(&bob.account),
                watch.event_type(),
                watch.to_content(),
            )
            .unwrap();
        alice
            .signaling
            .send(&[target(&bob.account)], &key_of(&bob).await, &room(), SignalBody::Watch)
            .await
            .unwrap();
        sync(&bob).await;
        let forged = inbox.next().now_or_never().flatten().expect("the forged one");
        let real = inbox.next().now_or_never().flatten().expect("the real one");
        assert_eq!(forged.sender_target(), real.sender_target());
        assert_eq!(forged.sender_master_key, None);
        assert_ne!(Some(&forged.sender_key), known[0].key.as_ref());
        assert!(real.is_signed_by(&registered));
        assert_eq!(Some(&real.sender_key), known[0].key.as_ref());
    }

    #[tokio::test]
    async fn only_well_formed_fresh_signals_are_passed_on() {
        let harness = FakeMatrixHarness::new();
        let clock = ManualClock::default();
        let rng = SeededRng::new(4);
        let alice = phone(&harness, &clock, true).await;
        let bob = phone(&harness, &clock, true).await;
        let mut inbox = bob.signaling.subscribe();
        let bob_device = [target(&bob.account)];
        let bob_key = key_of(&bob).await;
        let matrix = &alice.account.matrix;

        // Not a signal, a malformed offer and a well-formed one.
        matrix
            .send_to_device("org.usir.test.ping", &bob_device, &bob_key, json!({}))
            .await
            .unwrap();
        matrix
            .send_to_device(
                event_types::OFFER,
                &bob_device,
                &bob_key,
                json!({ "v": 1, "session_id": "x" }),
            )
            .await
            .unwrap();
        let fresh = alice
            .signaling
            .send(&bob_device, &bob_key, &room(), SignalBody::Watch)
            .await
            .unwrap();
        sync(&bob).await;
        assert_eq!(
            inbox.next().now_or_never().flatten().map(|got| got.signal),
            Some(fresh.signal)
        );
        assert!(inbox.next().now_or_never().is_none());

        // An offer that waited on the server past its 10 s and the 30 s
        // tolerance is dropped; a watch is valid for a day.
        alice
            .signaling
            .send(&bob_device, &bob_key, &room(), offer(&clock, &rng))
            .await
            .unwrap();
        let watch = alice
            .signaling
            .send(&bob_device, &bob_key, &room(), SignalBody::Watch)
            .await
            .unwrap();
        clock.advance(Duration::from_secs(41));
        sync(&bob).await;
        assert_eq!(
            inbox.next().now_or_never().flatten().map(|got| got.signal),
            Some(watch.signal)
        );
        assert!(inbox.next().now_or_never().is_none());
    }

    /// Once their servers have told the phones what time it is, a wrong clock
    /// does not keep them apart, whichever phone has it.
    #[tokio::test]
    async fn the_servers_help_out_when_the_clocks_do_not_agree() {
        for minutes in [-60, 60] {
            let harness = FakeMatrixHarness::new();
            let clock = ManualClock::default();
            let wrong = PhoneClock::new(Arc::new(clock.clone()));
            wrong.set_ahead(minutes);
            let mut alice = phone(&harness, &clock, true).await;
            let mut bob = phone(&harness, &clock, true).await;
            alice.signaling = MatrixSignaling::new(
                alice.account.matrix.clone(),
                Arc::new(wrong.clone()),
                SignalingConfig::default(),
            );
            for helps in [false, true] {
                if helps {
                    for phone in [&mut alice, &mut bob] {
                        let server = clock.clone();
                        let signaling = MatrixSignaling::new(
                            phone.account.matrix.clone(),
                            phone.signaling.clocks.phone.clone(),
                            SignalingConfig::default(),
                        );
                        phone.signaling = signaling.with_server_time(Arc::new(move || Some(server.now())));
                    }
                }
                for (from, to) in [(&alice, &bob), (&bob, &alice)] {
                    let mut inbox = to.signaling.subscribe();
                    let offer = offer(&clock, &SeededRng::new(5));
                    let sent = from
                        .signaling
                        .send(&[target(&to.account)], &key_of(to).await, &room(), offer)
                        .await
                        .unwrap();
                    sync(to).await;
                    let got = inbox.next().now_or_never().flatten().map(|got| got.signal);
                    assert_eq!(got.is_some(), helps, "{minutes}");
                    if let Some(got) = got {
                        assert_eq!(got.body, sent.signal.body);
                        // By the clock of the phone that got it.
                        assert_eq!(got.sent, to.signaling.clocks.phone.now());
                        assert_eq!(got.expires, got.sent + Duration::from_secs(10));
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn devices_without_cross_signing_are_reported() {
        let harness = FakeMatrixHarness::new();
        let clock = ManualClock::default();
        let alice = phone(&harness, &clock, true).await;
        let bob = phone(&harness, &clock, false).await;
        let sent = alice
            .signaling
            .send(
                &[target(&bob.account)],
                &key_of(&alice).await,
                &room(),
                SignalBody::Online,
            )
            .await
            .unwrap();
        assert_eq!(sent.report.failed, [target(&bob.account)]);
    }

    /// The server shows an impostor's identity and phone for bob after alice
    /// registered him: no signal tells the impostor that alice is online.
    #[tokio::test]
    async fn an_impostor_gets_no_signals() {
        let harness = FakeMatrixHarness::new();
        let clock = ManualClock::default();
        let alice = phone(&harness, &clock, true).await;
        let bob = phone(&harness, &clock, true).await;
        let registered = key_of(&bob).await;
        let client = Arc::new(harness.server().replace_identity(&bob.account.user_id).unwrap());
        let impostor = target(&TestAccount::new(client.clone()));
        let mut inbox =
            MatrixSignaling::new(client.clone(), Arc::new(clock.clone()), SignalingConfig::default()).subscribe();

        let shown = alice.account.matrix.devices(&bob.account.user_id).await.unwrap();
        assert_eq!(
            shown[0].device_id, impostor.device_id,
            "alice sees the impostor's phone"
        );
        let sent = alice
            .signaling
            .send(std::slice::from_ref(&impostor), &registered, &room(), SignalBody::Watch)
            .await
            .unwrap();
        assert_eq!(sent.report.failed, [impostor]);
        client.sync_once(Duration::ZERO).await.unwrap();
        assert!(inbox.next().now_or_never().is_none());
    }

    /// Syncs both phones and lets the connectors' tasks run, until
    /// `done` holds.
    async fn sync_until(phones: [&Phone; 2], done: impl Fn() -> bool) {
        for _ in 0..100 {
            if done() {
                return;
            }
            for phone in phones {
                sync(phone).await;
            }
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
        }
        panic!("did not get there in 100 syncs");
    }

    #[tokio::test]
    async fn connectors_set_up_channels_over_it() {
        let harness = FakeMatrixHarness::new();
        let clock = ManualClock::default();
        let alice = phone(&harness, &clock, true).await;
        let bob = phone(&harness, &clock, true).await;
        let alice_signaling = Arc::new(MatrixSignaling::new(
            alice.account.matrix.clone(),
            Arc::new(clock.clone()),
            SignalingConfig::default(),
        ));
        let bob_signaling = Arc::new(MatrixSignaling::new(
            bob.account.matrix.clone(),
            Arc::new(clock.clone()),
            SignalingConfig::default(),
        ));
        let mut bob_inbox = bob_signaling.subscribe();
        let p2p = FakeP2p::new(Arc::new(clock.clone()), Arc::new(SeededRng::new(6)));
        let alice_connector = p2p.connector(target(&alice.account), alice_signaling);
        let bob_connector = p2p.connector(target(&bob.account), bob_signaling);

        let offering = alice_connector
            .connect(ConnectRequest {
                room_id: room(),
                peer: target(&bob.account),
                master_key: key_of(&bob).await,
                relay_only: false,
            })
            .await
            .unwrap();
        // An engine asks for the identity of its peers before they call.
        let known = bob.account.matrix.devices(&alice.account.user_id).await.unwrap();
        assert_eq!(known[0].signed_by, Some(key_of(&alice).await));
        sync(&bob).await;
        let offer = bob_inbox.next().now_or_never().flatten().expect("the offer arrived");
        let answering = bob_connector
            .accept(&offer, &key_of(&alice).await, false)
            .await
            .unwrap();
        sync_until([&alice, &bob], || p2p.link(&offering.session_id()).is_some()).await;

        let a = offering.connected().now_or_never().expect("up").unwrap();
        let b = answering.connected().now_or_never().expect("up").unwrap();
        a.send(b"over matrix".to_vec()).await.unwrap();
        assert_eq!(b.recv().await.unwrap().unwrap(), b"over matrix");
        assert_eq!(a.connection_kind(), usir_types::ConnectionKind::Direct);
    }

    #[test]
    fn signals_from_unknown_devices_are_dropped() {
        let clock = ManualClock::default();
        let config = SignalingConfig::default();
        let signal = Signal::stamp(room(), clock.now(), &config, SignalBody::Watch);
        let mut event = ToDeviceEvent {
            sender: usir_types::UserId::new("@alice:hs1.usir.test"),
            sender_device: Some(usir_types::DeviceId::new("A1")),
            sender_key: Some(usir_types::DeviceKey::new("curve")),
            sender_master_key: None,
            event_type: signal.event_type().to_owned(),
            content: signal.to_content(),
        };
        assert!(incoming(event.clone(), clock.now().into(), &config).is_some());
        event.sender_device = None;
        assert!(incoming(event, clock.now().into(), &config).is_none());
    }
}
