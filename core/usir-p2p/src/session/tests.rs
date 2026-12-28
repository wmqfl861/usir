// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::executor::block_on;
use usir_testkit::clock::ManualClock;
use usir_testkit::platform::SeededRng;
use usir_testkit::transport::{LoopbackLink, loopback_pair};
use usir_types::error::codes as client_codes;
use usir_types::signaling::{HandshakeNonce, SessionId};
use usir_types::transport::{LocalKey, LocalPublicKey, MAX_FRAME_LEN, codes};
use usir_types::{ConnectionKind, DeviceId, Result, Rng, RoomId, Transport, UserId};

use super::*;

fn endpoint(user: &str, device: &str, fingerprint: u8) -> Endpoint {
    Endpoint {
        user_id: UserId::new(user),
        device_id: DeviceId::new(device),
        fingerprint: Fingerprint::from_bytes([fingerprint; 32]),
    }
}

fn webrtc() -> Binding {
    Binding::WebRtc {
        room_id: RoomId::new("!dm:hs1.usir.test"),
        session_id: SessionId::new("019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e"),
        offerer: endpoint("@alice:hs1.usir.test", "ALICEPHONE", 0xA1),
        answerer: endpoint("@bob:hs2.usir.test", "BOBPHONE", 0xB2),
        offer_nonce: HandshakeNonce::from_bytes([1; 32]),
        answer_nonce: HandshakeNonce::from_bytes([2; 32]),
    }
}

/// The static key pair of the listening phone in [`local`]: the same for
/// every call.
fn keypair() -> StaticKeypair {
    StaticKeypair::generate(Arc::new(SeededRng::new(9))).unwrap()
}

fn local() -> Binding {
    Binding::Local {
        user_id: UserId::new("@alice:hs1.usir.test"),
        device_id: DeviceId::new("ALICENEWPHONE"),
        public_key: keypair().public_key(),
        addresses: vec![
            "192.168.1.23:40001".parse().unwrap(),
            "[fd00:1234::23]:40001".parse().unwrap(),
        ],
        key: LocalKey::from_bytes([7; 32]),
    }
}

/// Changes one part of a local binding.
fn changed_local(part: &str) -> Binding {
    let mut binding = local();
    let Binding::Local {
        user_id,
        device_id,
        public_key,
        addresses,
        key,
    } = &mut binding
    else {
        unreachable!()
    };
    match part {
        "account" => *user_id = UserId::new("@mallory:hs1.usir.test"),
        "device" => *device_id = DeviceId::new("OTHERPHONE"),
        "public key" => *public_key = LocalPublicKey::from_bytes([9; 32]),
        "address" => addresses[0] = "192.168.1.24:40001".parse().unwrap(),
        "address order" => addresses.reverse(),
        "port" => addresses[1].set_port(40002),
        "key" => *key = LocalKey::from_bytes([8; 32]),
        _ => unreachable!("{part}"),
    }
    binding
}

/// Changes one part of a WebRTC binding.
fn changed(binding: &Binding, part: &str) -> Binding {
    let mut binding = binding.clone();
    let Binding::WebRtc {
        room_id,
        session_id,
        offerer,
        answerer,
        offer_nonce,
        answer_nonce,
    } = &mut binding
    else {
        unreachable!()
    };
    match part {
        "room" => *room_id = RoomId::new("!other:hs1.usir.test"),
        "session" => *session_id = SessionId::new("019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0f"),
        "offerer account" => offerer.user_id = UserId::new("@mallory:hs1.usir.test"),
        "offerer device" => offerer.device_id = DeviceId::new("OTHERPHONE"),
        "offerer fingerprint" => offerer.fingerprint = Fingerprint::from_bytes([0xEE; 32]),
        "answerer account" => answerer.user_id = UserId::new("@mallory:hs2.usir.test"),
        "answerer device" => answerer.device_id = DeviceId::new("OTHERPHONE"),
        "answerer fingerprint" => answerer.fingerprint = Fingerprint::from_bytes([0xEE; 32]),
        "offer nonce" => *offer_nonce = HandshakeNonce::from_bytes([3; 32]),
        "answer nonce" => *answer_nonce = HandshakeNonce::from_bytes([3; 32]),
        "roles" => std::mem::swap(offerer, answerer),
        "nonce order" => std::mem::swap(offer_nonce, answer_nonce),
        _ => unreachable!("{part}"),
    }
    binding
}

/// A loopback pair that carries Noise messages.
fn raw_pair() -> (Arc<dyn Transport>, Arc<dyn Transport>, LoopbackLink) {
    let clock = Arc::new(ManualClock::new(ManualClock::DEFAULT_START));
    let (a, b, link) = loopback_pair(clock, Arc::new(SeededRng::new(1)));
    link.set_max_frame_len(MAX_MESSAGE_LEN);
    (Arc::new(a), Arc::new(b), link)
}

/// The listening side's key pair when the responder's binding is local.
fn listening(binding: &Binding) -> Option<StaticKeypair> {
    matches!(binding, Binding::Local { .. }).then(keypair)
}

fn connect(
    initiator: (Arc<dyn Transport>, &Binding),
    responder: (Arc<dyn Transport>, &Binding),
) -> (Result<SecureTransport>, Result<SecureTransport>) {
    let keypair = listening(responder.1);
    block_on(futures::future::join(
        secure(
            initiator.0,
            initiator.1,
            Role::Initiator,
            None,
            Arc::new(SeededRng::new(11)),
        ),
        secure(
            responder.0,
            responder.1,
            Role::Responder,
            keypair.as_ref(),
            Arc::new(SeededRng::new(22)),
        ),
    ))
}

fn connected(binding: &Binding) -> (SecureTransport, SecureTransport, LoopbackLink) {
    let (a, b, link) = raw_pair();
    let (a, b) = connect((a, binding), (b, binding));
    (a.unwrap(), b.unwrap(), link)
}

fn code<T: std::fmt::Debug>(result: Result<T>) -> String {
    result.unwrap_err().code
}

#[test]
fn both_sides_agree_and_frames_go_both_ways() {
    for binding in [webrtc(), local()] {
        let (a, b, link) = connected(&binding);
        assert_eq!(a.handshake_hash(), b.handshake_hash());
        // The handshake is two messages of 48 bytes.
        assert_eq!(link.stats(0).sent, 1);
        assert_eq!(link.stats(1).sent, 1);

        block_on(async {
            for frame in [b"hello".to_vec(), Vec::new(), vec![0x5A; MAX_FRAME_LEN]] {
                a.send(frame.clone()).await.unwrap();
                assert_eq!(b.recv().await.unwrap(), Some(frame.clone()));
                b.send(frame.clone()).await.unwrap();
                assert_eq!(a.recv().await.unwrap(), Some(frame));
            }
        });
        assert_eq!(a.max_frame_len(), MAX_FRAME_LEN);
        link.set_connection_kind(ConnectionKind::Relayed);
        assert_eq!(b.connection_kind(), ConnectionKind::Relayed);

        block_on(a.close());
        assert!(!b.is_open());
        assert_eq!(block_on(b.recv()).unwrap(), None);
    }
}

#[test]
fn frames_on_the_wire_are_encrypted() {
    let (raw_a, raw_b, _link) = raw_pair();
    let (a, b) = connect((raw_a, &webrtc()), (raw_b.clone(), &webrtc()));
    let (a, _b) = (a.unwrap(), b.unwrap());
    let frame = b"a frame in the clear".to_vec();
    block_on(a.send(frame.clone())).unwrap();
    // Read the responder's raw end, below the session layer.
    let wire = block_on(raw_b.recv()).unwrap().unwrap();
    assert_eq!(wire.len(), frame.len() + TAG_LEN);
    assert!(!wire.windows(frame.len()).any(|w| w == frame.as_slice()));
}

#[test]
fn each_session_has_its_own_keys() {
    // The same binding twice: the ephemeral keys differ, so do the sessions.
    let (a, _b, _link) = connected(&webrtc());
    let (raw_a, raw_b, _link) = raw_pair();
    let (c, d) = block_on(futures::future::join(
        secure(raw_a, &webrtc(), Role::Initiator, None, Arc::new(SeededRng::new(33))),
        secure(raw_b, &webrtc(), Role::Responder, None, Arc::new(SeededRng::new(44))),
    ));
    let (c, _d) = (c.unwrap(), d.unwrap());
    assert_ne!(a.handshake_hash(), c.handshake_hash());
}

#[test]
fn every_bound_part_must_match() {
    let parts = [
        "room",
        "session",
        "offerer account",
        "offerer device",
        "offerer fingerprint",
        "answerer account",
        "answerer device",
        "answerer fingerprint",
        "offer nonce",
        "answer nonce",
        "roles",
        "nonce order",
    ];
    for part in parts {
        let (a, b, link) = raw_pair();
        let (a, b) = connect((a, &webrtc()), (b, &changed(&webrtc(), part)));
        assert_eq!(code(b), codes::CONNECT_FAILED, "{part}: responder");
        assert_eq!(code(a), codes::CONNECT_FAILED, "{part}: initiator");
        assert!(!link.is_open(), "{part}");
        // The responder gave up on the first message and sent nothing.
        assert_eq!(link.stats(1).sent, 0, "{part}");
    }

    // The dialing phone read another QR code than the one the listening
    // phone shows: one part differs.
    for part in [
        "account",
        "device",
        "public key",
        "address",
        "address order",
        "port",
        "key",
    ] {
        let (a, b, link) = raw_pair();
        let (a, b) = connect((a, &changed_local(part)), (b, &local()));
        assert_eq!(code(b), codes::CONNECT_FAILED, "{part}: listening side");
        assert_eq!(code(a), codes::CONNECT_FAILED, "{part}: dialing side");
        assert_eq!(link.stats(1).sent, 0, "{part}");
    }
    // A WebRTC handshake does not complete with a face-to-face one.
    let (a, b, _link) = raw_pair();
    let (a, b) = connect((a, &webrtc()), (b, &local()));
    assert_eq!(code(b), codes::CONNECT_FAILED);
    assert_eq!(code(a), codes::CONNECT_FAILED);
}

#[test]
fn only_the_listening_side_has_a_static_key() {
    let rng: Arc<dyn Rng> = Arc::new(SeededRng::new(3));
    let other = StaticKeypair::generate(rng.clone()).unwrap();
    assert_ne!(other.public_key(), keypair().public_key());
    assert_eq!(format!("{other:?}"), "StaticKeypair(<hidden>)");
    let refused = [
        (webrtc(), Role::Responder, Some(keypair())),
        (webrtc(), Role::Initiator, Some(keypair())),
        (local(), Role::Initiator, Some(keypair())),
        (local(), Role::Responder, None),
        // Not the key pair of the invite.
        (local(), Role::Responder, Some(other)),
    ];
    for (binding, role, keypair) in refused {
        let result = Handshake::new(&binding, role, keypair.as_ref(), rng.clone());
        assert_eq!(code(result), client_codes::INVALID_INPUT, "{binding:?} {role:?}");
    }
    let (a, b, link) = raw_pair();
    let result = block_on(secure(a, &local(), Role::Responder, None, rng.clone()));
    assert_eq!(code(result), client_codes::INVALID_INPUT);
    assert!(!link.is_open());
    drop(b);
}

#[test]
fn the_two_kinds_of_channel_use_their_own_pattern() {
    assert_eq!(webrtc().noise_protocol(), NOISE_PROTOCOL_WEBRTC);
    assert_eq!(local().noise_protocol(), NOISE_PROTOCOL_LOCAL);
    assert_eq!(NOISE_PROTOCOL_WEBRTC, "Noise_NNpsk0_25519_ChaChaPoly_SHA256");
    assert_eq!(NOISE_PROTOCOL_LOCAL, "Noise_NKpsk0_25519_ChaChaPoly_SHA256");
}

#[test]
fn the_pre_shared_key_depends_on_both_nonces_in_order() {
    let keys = [
        webrtc().psk(),
        changed(&webrtc(), "offer nonce").psk(),
        changed(&webrtc(), "answer nonce").psk(),
        changed(&webrtc(), "nonce order").psk(),
        local().psk(),
    ];
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            assert_ne!(**a, **b);
        }
    }
    // The room, session and accounts are in the prologue, not in the key.
    assert_eq!(*changed(&webrtc(), "room").psk(), *webrtc().psk());
}

#[test]
fn the_local_prologue_is_laid_out_as_documented() {
    let mut addresses = vec![4, 192, 168, 1, 23, 0x9c, 0x41, 6, 0xfd, 0, 0x12, 0x34];
    addresses.extend_from_slice(&[0; 11]);
    addresses.extend_from_slice(&[0x23, 0x9c, 0x41]);
    let public_key = keypair().public_key();
    let mut expected = b"usir.p2p\0\0\0\x01".to_vec();
    for field in [
        &b"local"[..],
        b"@alice:hs1.usir.test",
        b"ALICENEWPHONE",
        public_key.as_bytes(),
        &addresses,
    ] {
        expected.extend_from_slice(&(field.len() as u16).to_be_bytes());
        expected.extend_from_slice(field);
    }
    assert_eq!(local().prologue().unwrap(), expected);

    let mut too_long = local();
    if let Binding::Local { user_id, .. } = &mut too_long {
        *user_id = UserId::new("@".repeat(65_536));
    }
    assert_eq!(code(too_long.prologue()), client_codes::INVALID_INPUT);
    let mut zoned = local();
    if let Binding::Local { addresses, .. } = &mut zoned {
        addresses[1] = "[fe80::1%3]:40001".parse().unwrap();
    }
    assert_eq!(code(zoned.prologue()), client_codes::INVALID_INPUT);
}

/// What a test does to the messages one side sends, by index (the
/// handshake message is index 0).
#[derive(Clone, Copy, Debug)]
enum Meddle {
    FlipBit(usize),
    Duplicate(usize),
    Drop(usize),
}

/// A raw channel that meddles with what it sends.
struct Meddling {
    inner: Arc<dyn Transport>,
    sent: AtomicUsize,
    meddle: Mutex<Option<Meddle>>,
}

impl Meddling {
    fn new(inner: Arc<dyn Transport>, meddle: Meddle) -> Arc<Self> {
        Arc::new(Self {
            inner,
            sent: AtomicUsize::new(0),
            meddle: Mutex::new(Some(meddle)),
        })
    }
}

#[async_trait]
impl Transport for Meddling {
    async fn send(&self, mut frame: Vec<u8>) -> Result<()> {
        let index = self.sent.fetch_add(1, Ordering::SeqCst);
        let meddle = *self.meddle.lock().unwrap();
        match meddle {
            Some(Meddle::FlipBit(i)) if i == index => {
                let last = frame.len() - 1;
                frame[last] ^= 1;
                self.inner.send(frame).await
            }
            Some(Meddle::Duplicate(i)) if i == index => {
                self.inner.send(frame.clone()).await?;
                self.inner.send(frame).await
            }
            Some(Meddle::Drop(i)) if i == index => Ok(()),
            _ => self.inner.send(frame).await,
        }
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        self.inner.recv().await
    }

    async fn close(&self) {
        self.inner.close().await
    }

    fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    fn connection_kind(&self) -> ConnectionKind {
        self.inner.connection_kind()
    }

    fn max_frame_len(&self) -> usize {
        self.inner.max_frame_len()
    }
}

#[test]
fn a_changed_handshake_message_fails_the_handshake() {
    for (side, meddle) in [(0, Meddle::FlipBit(0)), (1, Meddle::FlipBit(0))] {
        let (a, b, link) = raw_pair();
        let (a, b): (Arc<dyn Transport>, Arc<dyn Transport>) = if side == 0 {
            (Meddling::new(a, meddle), b)
        } else {
            (a, Meddling::new(b, meddle))
        };
        let (a, b) = connect((a, &webrtc()), (b, &webrtc()));
        assert_eq!(code(a), codes::CONNECT_FAILED, "{side}");
        if side == 0 {
            assert_eq!(code(b), codes::CONNECT_FAILED);
        } else {
            // The responder is done once it has sent its message; it learns
            // that the initiator gave up when the channel closes.
            let b = b.unwrap();
            assert!(!b.is_open());
            assert_eq!(block_on(b.recv()).unwrap(), None);
        }
        assert!(!link.is_open());
    }
}

/// Both sides have the channel for files that `raw` has, with nonces of its
/// own: a message that somebody moves from one to the other does not pass.
#[test]
fn the_channel_for_files_has_nonces_of_its_own() {
    let (a, b, _) = connected(&webrtc());
    let (a_files, b_files) = (a.files().unwrap(), b.files().unwrap());
    assert!(a_files.files().is_none());
    assert_eq!(a_files.max_frame_len(), MAX_FRAME_LEN);
    block_on(async {
        // Neither counts the messages of the other.
        for text in ["one", "two"] {
            a_files.send(text.as_bytes().to_vec()).await.unwrap();
            a.send(text.as_bytes().to_vec()).await.unwrap();
        }
        b_files.send(b"back".to_vec()).await.unwrap();
        for text in ["one", "two"] {
            assert_eq!(b.recv().await.unwrap(), Some(text.as_bytes().to_vec()));
        }
        for text in ["one", "two"] {
            assert_eq!(b_files.recv().await.unwrap(), Some(text.as_bytes().to_vec()));
        }
        assert_eq!(a_files.recv().await.unwrap(), Some(b"back".to_vec()));
    });

    for to_files in [true, false] {
        let (a, b, link) = raw_pair();
        let ((raw, raw_files), theirs) = ((a.clone(), a.files().unwrap()), b.clone());
        let (a, b) = connect((a, &webrtc()), (b, &webrtc()));
        let (a, b) = (a.unwrap(), b.unwrap());
        block_on(async {
            // The first message of the one, given to the other as its first.
            if to_files {
                a.send(b"hello".to_vec()).await.unwrap();
                let message = theirs.recv().await.unwrap().unwrap();
                raw_files.send(message).await.unwrap();
                assert_eq!(code(b.files().unwrap().recv().await), client_codes::CLOSED);
            } else {
                a.files().unwrap().send(b"hello".to_vec()).await.unwrap();
                let message = theirs.files().unwrap().recv().await.unwrap().unwrap();
                raw.send(message).await.unwrap();
                assert_eq!(code(b.recv().await), client_codes::CLOSED);
            }
        });
        assert!(!link.is_open(), "{to_files}");
        assert!(!a.is_open() && !a.files().unwrap().is_open());
    }
}

/// Without one below there is none.
#[test]
fn a_channel_without_one_for_files_stays_so() {
    let (a, b, _) = raw_pair();
    let nothing = Meddle::Drop(usize::MAX);
    let (a, _) = connect(
        (Meddling::new(a, nothing), &local()),
        (Meddling::new(b, nothing), &local()),
    );
    assert!(a.unwrap().files().is_none());
}

#[test]
fn a_changed_replayed_or_missing_frame_closes_the_channel() {
    for meddle in [Meddle::FlipBit(1), Meddle::Duplicate(1), Meddle::Drop(1)] {
        let (a, b, link) = raw_pair();
        let (a, b) = connect((Meddling::new(a, meddle), &webrtc()), (b, &webrtc()));
        let (a, b) = (a.unwrap(), b.unwrap());
        block_on(async {
            a.send(b"first".to_vec()).await.unwrap();
            a.send(b"second".to_vec()).await.unwrap();
            let first = b.recv().await;
            match meddle {
                // A duplicate passes once, then fails as a replay.
                Meddle::Duplicate(_) => {
                    assert_eq!(first.unwrap(), Some(b"first".to_vec()));
                    assert_eq!(code(b.recv().await), client_codes::CLOSED, "{meddle:?}");
                }
                _ => assert_eq!(code(first), client_codes::CLOSED, "{meddle:?}"),
            }
        });
        assert!(!link.is_open(), "{meddle:?}");
        assert!(!a.is_open());
        assert_eq!(block_on(b.recv()).unwrap(), None);
    }
}

#[test]
fn frames_beyond_the_limit_are_refused() {
    let (a, b, _link) = connected(&webrtc());
    assert_eq!(
        code(block_on(a.send(vec![0; MAX_FRAME_LEN + 1]))),
        client_codes::INVALID_INPUT
    );
    assert!(a.is_open());
    block_on(a.send(vec![1; MAX_FRAME_LEN])).unwrap();
    assert_eq!(block_on(b.recv()).unwrap().map(|f| f.len()), Some(MAX_FRAME_LEN));
}

#[test]
fn a_closed_channel_fails_the_handshake_and_sends_fail_after_close() {
    let (a, b, link) = raw_pair();
    link.disconnect();
    let (a, b) = connect((a, &webrtc()), (b, &webrtc()));
    assert_eq!(code(a), codes::CONNECT_FAILED);
    assert_eq!(code(b), codes::CONNECT_FAILED);

    let (a, _b, _link) = connected(&local());
    block_on(a.close());
    assert_eq!(code(block_on(a.send(b"late".to_vec()))), client_codes::CLOSED);
}

#[test]
fn a_channel_that_cannot_carry_noise_messages_is_refused() {
    let (a, b, link) = raw_pair();
    link.set_max_frame_len(MAX_FRAME_LEN);
    let (a, b) = connect((a, &webrtc()), (b, &webrtc()));
    assert_eq!(code(a), client_codes::INVALID_INPUT);
    assert_eq!(code(b), client_codes::INVALID_INPUT);
}

#[test]
fn handshake_messages_must_be_exactly_two_keys_long() {
    let rng = Arc::new(SeededRng::new(5));
    let mut initiator = Handshake::new(&webrtc(), Role::Initiator, None, rng.clone()).unwrap();
    let first = initiator.write_message().unwrap();
    assert_eq!(first.len(), HANDSHAKE_MESSAGE_LEN);
    for message in [
        [first.as_slice(), &[0]].concat(),
        first[..HANDSHAKE_MESSAGE_LEN - 1].to_vec(),
    ] {
        let mut responder = Handshake::new(&webrtc(), Role::Responder, None, rng.clone()).unwrap();
        assert_eq!(code(responder.read_message(&message)), codes::CONNECT_FAILED);
    }
    let mut responder = Handshake::new(&webrtc(), Role::Responder, None, rng.clone()).unwrap();
    responder.read_message(&first).unwrap();
    assert!(responder.is_my_turn());
    let second = responder.write_message().unwrap();
    assert!(responder.is_finished());
    initiator.read_message(&second).unwrap();
    let (a, b) = (initiator.finish().unwrap(), responder.finish().unwrap());
    assert_eq!(a.handshake_hash(), b.handshake_hash());
    assert!(a.is_initiator() && !b.is_initiator());
    let message = a.encrypt(0, b"x").unwrap();
    assert_eq!(b.decrypt(0, &message), Some(b"x".to_vec()));
    assert_eq!(b.decrypt(1, &message), None);
    // Each direction has its own key.
    assert_eq!(a.decrypt(0, &message), None);
}

#[test]
fn fingerprints_read_and_write_the_sdp_form() {
    let fingerprint = Fingerprint::from_bytes(std::array::from_fn(|i| i as u8 * 8));
    let sdp = fingerprint.to_sdp();
    assert!(sdp.starts_with("sha-256 00:08:10:18:"), "{sdp}");
    assert_eq!(Fingerprint::from_sdp(&sdp), Some(fingerprint));
    assert_eq!(Fingerprint::from_sdp(&sdp.to_lowercase()), Some(fingerprint));
    assert_eq!(
        Fingerprint::from_sdp(&sdp.replace("sha-256", "SHA-256")),
        Some(fingerprint)
    );
    assert_eq!(format!("{fingerprint:?}"), format!("Fingerprint({sdp})"));
    for bad in [
        sdp.replace("sha-256", "sha-1"),
        sdp.replace(' ', ""),
        format!("{sdp}:00"),
        sdp[..sdp.len() - 3].to_string(),
        sdp.replace("00:08", "0:008"),
        sdp.replace("00:", "0G:"),
        sdp.replace("00:", "+0:"),
        String::new(),
    ] {
        assert_eq!(Fingerprint::from_sdp(&bad), None, "{bad}");
    }
}
