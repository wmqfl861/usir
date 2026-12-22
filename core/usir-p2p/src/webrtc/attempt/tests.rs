// SPDX-License-Identifier: AGPL-3.0-only

//! The two races of an attempt with the clock and the connector, without
//! WebRTC: a deadline whose sleep starts after the clock moved on, and an
//! answer that comes in while the expired offer's attempt ends.

use std::sync::atomic::{AtomicBool, Ordering};

use futures::FutureExt;
use usir_testkit::clock::ManualClock;
use usir_testkit::platform::SeededRng;
use usir_testkit::signaling::{FakeSignalingNetwork, fake_master_key};
use usir_types::signaling::{SessionDescription, SignalingConfig};
use usir_types::{DeviceId, UserId};

use super::*;

/// A clock that moves on `jump` when the first sleep is asked for, before
/// that sleep starts: what a test moving its manual clock on another
/// thread can do at any moment.
struct Jumping {
    clock: ManualClock,
    jump: Duration,
    jumped: AtomicBool,
}

impl Jumping {
    fn new(jump: Duration) -> Self {
        Self {
            clock: ManualClock::default(),
            jump,
            jumped: AtomicBool::new(false),
        }
    }
}

#[async_trait]
impl Clock for Jumping {
    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    async fn sleep(&self, duration: Duration) {
        if !self.jumped.swap(true, Ordering::SeqCst) {
            self.clock.advance(self.jump);
        }
        self.clock.sleep(duration).await;
    }
}

#[test]
fn a_deadline_waits_for_the_clock() {
    let clock = ManualClock::default();
    let wake = clock.now().saturating_add(Duration::from_secs(10));
    let mut sleeping = pin!(sleep_until(&clock, wake));
    assert!(sleeping.as_mut().now_or_never().is_none());
    clock.advance(Duration::from_millis(9_999));
    assert!(sleeping.as_mut().now_or_never().is_none());
    clock.advance(Duration::from_millis(1));
    assert!(sleeping.as_mut().now_or_never().is_some());
    assert_eq!(clock.pending_sleeps(), 0);
}

#[test]
fn a_deadline_holds_when_the_clock_moves_as_the_sleep_starts() {
    // Past the deadline as the sleep starts: done at once, where a sleep of
    // the 10 s computed before would end 11 s late.
    let past = Jumping::new(Duration::from_secs(11));
    let wake = past.now().saturating_add(Duration::from_secs(10));
    assert!(sleep_until(&past, wake).now_or_never().is_some());

    // Short of it: the sleep that counts ends at the deadline, not 4 s
    // after it.
    let short = Jumping::new(Duration::from_secs(4));
    let wake = short.now().saturating_add(Duration::from_secs(10));
    let mut sleeping = pin!(sleep_until(&short, wake));
    assert!(sleeping.as_mut().now_or_never().is_none());
    assert_eq!(short.clock.next_deadline(), Some(wake));
    assert_eq!(short.clock.pending_sleeps(), 1);
    short.clock.advance(Duration::from_millis(5_999));
    assert!(sleeping.as_mut().now_or_never().is_none());
    short.clock.advance(Duration::from_millis(1));
    assert!(sleeping.as_mut().now_or_never().is_some());
}

#[tokio::test]
async fn an_answer_that_comes_in_as_the_offer_expires_gets_one_bye() {
    let clock = Arc::new(ManualClock::default());
    let rng = SeededRng::new(7);
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice = DeviceTarget {
        user_id: UserId::new("@alice:hs1.usir.test"),
        device_id: DeviceId::new("PHONE"),
    };
    let bob = DeviceTarget {
        user_id: UserId::new("@bob:hs1.usir.test"),
        device_id: DeviceId::new("PHONE"),
    };
    let _bob_signaling = network.device(bob.clone());
    let room_id = RoomId::new("!dm:hs1.usir.test");
    let now = clock.now();
    let session_id = SessionId::generate(now, &rng);
    let sessions = Arc::new(Mutex::new(Sessions::default()));
    let (attempt, mut inputs) = Attempt::new(
        Role::Offerer,
        session_id.clone(),
        room_id,
        bob.clone(),
        fake_master_key(&bob.user_id),
        now,
        now.saturating_add(Duration::from_secs(30)),
        clock.clone(),
        Arc::new(network.device(alice.clone())),
        Arc::downgrade(&sessions),
    );
    let attempt = Arc::new(attempt);
    lock(&sessions).live.insert(session_id.clone(), attempt.clone());

    // The connector hands the answer on while the attempt is still live,
    // just as the task decides that the offer expired.
    attempt.deliver(SignalBody::Answer(SessionDescription {
        session_id: session_id.clone(),
        sdp: String::new(),
        nonce: HandshakeNonce::generate(&rng),
        relay_only: false,
    }));
    attempt
        .fail(
            timeout("the offer expired without an answer"),
            None,
            Some(SESSION_MEMORY),
        )
        .await;
    attempt.refuse_late_answer(&mut inputs).await;

    let byes: Vec<_> = network
        .sent()
        .into_iter()
        .filter(|record| record.from == alice && record.signal.body.session_id() == Some(&session_id))
        .map(|record| record.signal.body)
        .collect();
    assert!(
        matches!(byes.as_slice(), [SignalBody::Bye(bye)] if bye.reason == ByeReason::TIMEOUT),
        "{byes:?}"
    );
    // The connector would not send a second one for another copy.
    let sessions = lock(&sessions);
    assert!(sessions.live.is_empty() && sessions.expired.is_empty());
}
