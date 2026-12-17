// SPDX-License-Identifier: AGPL-3.0-only

//! The handshake vectors of C5 (`contracts/testvectors/p2p/handshake.json`):
//! snow, with our binding, gives the same bytes as the reference
//! implementation, and rejects what it rejects.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::Value as Json;
use usir_p2p::session::{
    Binding, Endpoint, Fingerprint, Handshake, PROTOCOL_VERSION, Role, SessionKeys, StaticKeypair,
};
use usir_types::signaling::{HandshakeNonce, SessionId};
use usir_types::transport::{LocalKey, LocalPublicKey};
use usir_types::{DeviceId, Rng, RoomId, UserId};

fn load(rel: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/testvectors")
        .join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let data: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(data["format"], "usir-testvectors-v1", "{rel}");
    data
}

fn text<'a>(value: &'a Json, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_else(|| panic!("no {field} in {value}"))
}

fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "{text}");
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn hex(value: &Json, field: &str) -> Vec<u8> {
    unhex(text(value, field))
}

fn hex32(value: &Json, field: &str) -> [u8; 32] {
    hex(value, field).try_into().unwrap()
}

fn endpoint(value: &Json) -> Endpoint {
    Endpoint {
        user_id: UserId::new(text(value, "user_id")),
        device_id: DeviceId::new(text(value, "device_id")),
        fingerprint: Fingerprint::from_sdp(text(value, "fingerprint")).unwrap(),
    }
}

fn binding(value: &Json) -> Binding {
    match text(value, "kind") {
        "webrtc" => Binding::WebRtc {
            room_id: RoomId::new(text(value, "room_id")),
            session_id: SessionId::new(text(value, "session_id")),
            offerer: endpoint(&value["offerer"]),
            answerer: endpoint(&value["answerer"]),
            offer_nonce: HandshakeNonce::from_bytes(hex32(value, "offer_nonce_hex")),
            answer_nonce: HandshakeNonce::from_bytes(hex32(value, "answer_nonce_hex")),
        },
        "local" => Binding::Local {
            user_id: UserId::new(text(value, "user_id")),
            device_id: DeviceId::new(text(value, "device_id")),
            public_key: LocalPublicKey::from_bytes(hex32(value, "public_key_hex")),
            addresses: value["addresses"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().parse().unwrap())
                .collect(),
            key: LocalKey::from_bytes(hex32(value, "key_hex")),
        },
        other => panic!("unknown kind {other}"),
    }
}

/// Hands out the given bytes, then nothing more.
struct Fixed(Mutex<VecDeque<u8>>);

impl Fixed {
    fn new(bytes: Vec<u8>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(bytes.into())))
    }
}

impl Rng for Fixed {
    fn fill_bytes(&self, dest: &mut [u8]) {
        let mut bytes = self.0.lock().unwrap();
        assert!(
            bytes.len() >= dest.len(),
            "the handshake drew more randomness than its ephemeral key"
        );
        for byte in dest {
            *byte = bytes.pop_front().unwrap();
        }
    }
}

/// The listening phone's static key pair of a face-to-face session.
fn listening(session: &Json) -> Option<StaticKeypair> {
    session
        .get("responder_static_hex")
        .map(|_| StaticKeypair::generate(Fixed::new(hex(session, "responder_static_hex"))).unwrap())
}

fn handshake(binding: &Binding, role: Role, session: &Json) -> Handshake {
    let (key, keypair) = match role {
        Role::Initiator => ("initiator_ephemeral_hex", None),
        Role::Responder => ("responder_ephemeral_hex", listening(session)),
    };
    Handshake::new(binding, role, keypair.as_ref(), Fixed::new(hex(session, key))).unwrap()
}

/// Both sides of a session from the vectors, through the handshake.
fn keys(session: &Json) -> (SessionKeys, SessionKeys) {
    let binding = binding(&session["binding"]);
    let mut initiator = handshake(&binding, Role::Initiator, session);
    let mut responder = handshake(&binding, Role::Responder, session);
    responder.read_message(&initiator.write_message().unwrap()).unwrap();
    initiator.read_message(&responder.write_message().unwrap()).unwrap();
    (initiator.finish().unwrap(), responder.finish().unwrap())
}

fn sessions(data: &Json) -> &[Json] {
    data["sessions"].as_array().unwrap()
}

fn session<'a>(data: &'a Json, id: &str) -> &'a Json {
    sessions(data).iter().find(|s| s["id"] == id).unwrap()
}

#[test]
fn the_protocols_are_the_ones_of_the_vectors() {
    let data = load("p2p/handshake.json");
    assert_eq!(data["protocol_version"], PROTOCOL_VERSION);
    for session in sessions(&data) {
        assert_eq!(text(session, "protocol"), binding(&session["binding"]).noise_protocol());
        if let Some(keypair) = listening(session) {
            let Binding::Local { public_key, .. } = binding(&session["binding"]) else {
                panic!("a static key on a WebRTC channel")
            };
            assert_eq!(keypair.public_key(), public_key);
        }
    }
}

#[test]
fn sessions_give_the_same_bytes() {
    let data = load("p2p/handshake.json");
    assert_eq!(sessions(&data).len(), 2);
    for session in sessions(&data) {
        let id = text(session, "id");
        let binding = binding(&session["binding"]);
        assert_eq!(binding.prologue().unwrap(), hex(session, "prologue_hex"), "{id}");
        assert_eq!(*binding.psk(), hex32(session, "psk_hex"), "{id}");

        let messages: Vec<Vec<u8>> = session["messages_hex"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| unhex(m.as_str().unwrap()))
            .collect();
        let mut initiator = handshake(&binding, Role::Initiator, session);
        let mut responder = handshake(&binding, Role::Responder, session);
        let first = initiator.write_message().unwrap();
        assert_eq!(first, messages[0], "{id}: message 1");
        assert_eq!(first[..32], hex(session, "initiator_ephemeral_public_hex")[..], "{id}");
        responder.read_message(&first).unwrap();
        let second = responder.write_message().unwrap();
        assert_eq!(second, messages[1], "{id}: message 2");
        assert_eq!(second[..32], hex(session, "responder_ephemeral_public_hex")[..], "{id}");
        initiator.read_message(&second).unwrap();
        let (initiator, responder) = (initiator.finish().unwrap(), responder.finish().unwrap());
        assert_eq!(
            initiator.handshake_hash()[..],
            hex(session, "handshake_hash_hex")[..],
            "{id}"
        );
        assert_eq!(responder.handshake_hash(), initiator.handshake_hash(), "{id}");

        let mut count = [0u64; 2];
        for message in session["transport"].as_array().unwrap() {
            let (sender, receiver, side) = match text(message, "from") {
                "initiator" => (&initiator, &responder, 0),
                "responder" => (&responder, &initiator, 1),
                other => panic!("{other}"),
            };
            let nonce = message["nonce"].as_u64().unwrap();
            assert_eq!(nonce, count[side], "{id}: nonces count each direction from 0");
            count[side] += 1;
            let frame = hex(message, "frame_hex");
            let wire = hex(message, "message_hex");
            assert_eq!(sender.encrypt(nonce, &frame).unwrap(), wire, "{id}: nonce {nonce}");
            assert_eq!(receiver.decrypt(nonce, &wire), Some(frame), "{id}: nonce {nonce}");
        }
    }
}

#[test]
fn a_responder_with_another_binding_rejects_message_1() {
    let data = load("p2p/handshake.json");
    let mismatches = data["mismatches"].as_array().unwrap();
    assert!(mismatches.len() >= 19);
    for case in mismatches {
        let id = text(case, "id");
        let session = session(&data, text(case, "session"));
        let mine = binding(&case["initiator_binding"]);
        let theirs = binding(&case["responder_binding"]);
        assert_ne!(mine, theirs, "{id}");
        for (side, binding) in [("initiator", &mine), ("responder", &theirs)] {
            assert_eq!(
                binding.prologue().unwrap(),
                hex(case, &format!("{side}_prologue_hex")),
                "{id}"
            );
            assert_eq!(*binding.psk(), hex32(case, &format!("{side}_psk_hex")), "{id}");
        }
        let mut initiator = handshake(&mine, Role::Initiator, session);
        let first = initiator.write_message().unwrap();
        assert_eq!(first, hex(case, "message_1_hex"), "{id}");
        let mut responder = handshake(&theirs, Role::Responder, session);
        assert!(responder.read_message(&first).is_err(), "{id}: accepted");
        assert_eq!(case["result"], "rejected");
    }
}

#[test]
fn changed_and_replayed_messages_are_rejected() {
    let data = load("p2p/handshake.json");
    let rejections = data["rejections"].as_array().unwrap();
    assert!(rejections.len() >= 20);
    for case in rejections {
        let id = text(case, "id");
        let session = session(&data, text(case, "session"));
        let binding = binding(&session["binding"]);
        let message = hex(case, "message_hex");
        let rejected = match text(case, "stage") {
            "message-1" => handshake(&binding, Role::Responder, session)
                .read_message(&message)
                .is_err(),
            "message-2" => {
                let mut initiator = handshake(&binding, Role::Initiator, session);
                initiator.write_message().unwrap();
                initiator.read_message(&message).is_err()
            }
            "transport" => {
                let (initiator, responder) = keys(session);
                let receiver = match text(case, "to") {
                    "initiator" => initiator,
                    "responder" => responder,
                    other => panic!("{other}"),
                };
                receiver.decrypt(case["nonce"].as_u64().unwrap(), &message).is_none()
            }
            other => panic!("unknown stage {other}"),
        };
        assert!(rejected, "{id}: accepted");
        assert_eq!(case["result"], "rejected");
    }
}
