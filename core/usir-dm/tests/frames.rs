// SPDX-License-Identifier: AGPL-3.0-only

//! The frame vectors of C5 (`contracts/testvectors/p2p/frames.json`): prost
//! writes the same bytes as the reference encoder and reads them back to
//! the same frame.

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use prost::Message as _;
use serde_json::{Map, Value as Json, json};
use usir_dm::frame::v1::frame::Body;
use usir_dm::frame::v1::{Ack, FilePart, Frame, MsgKind, Policy, Summary};
use usir_dm::frame::{decode, encode};

fn load(rel: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/testvectors")
        .join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let data: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(data["format"], "usir-testvectors-v1", "{rel}");
    data
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// A message in the proto3 JSON mapping, built field by field: defaults
/// left out, 64-bit numbers as strings, bytes in standard base64.
#[derive(Default)]
struct Object(Map<String, Json>);

impl Object {
    fn u64(mut self, name: &str, value: u64) -> Self {
        if value != 0 {
            self.0.insert(name.into(), json!(value.to_string()));
        }
        self
    }

    fn u32(mut self, name: &str, value: u32) -> Self {
        if value != 0 {
            self.0.insert(name.into(), json!(value));
        }
        self
    }

    fn bool(mut self, name: &str, value: bool) -> Self {
        if value {
            self.0.insert(name.into(), json!(true));
        }
        self
    }

    fn text(mut self, name: &str, value: &str) -> Self {
        if !value.is_empty() {
            self.0.insert(name.into(), json!(value));
        }
        self
    }

    fn bytes(mut self, name: &str, value: &[u8]) -> Self {
        if !value.is_empty() {
            self.0.insert(name.into(), json!(STANDARD.encode(value)));
        }
        self
    }

    fn object(mut self, name: &str, value: Option<Json>) -> Self {
        if let Some(value) = value {
            self.0.insert(name.into(), value);
        }
        self
    }

    fn list(mut self, name: &str, value: Vec<Json>) -> Self {
        if !value.is_empty() {
            self.0.insert(name.into(), Json::Array(value));
        }
        self
    }

    fn done(self) -> Json {
        Json::Object(self.0)
    }
}

fn policy(policy: &Policy) -> Json {
    Object::default()
        .bool("never_server", policy.never_server)
        .bool("hide_ip", policy.hide_ip)
        .u64("clock", policy.clock)
        .done()
}

fn ack(ack: &Ack) -> Json {
    let gaps = ack
        .gaps
        .iter()
        .map(|gap| Object::default().u64("first", gap.first).u64("last", gap.last).done())
        .collect();
    Object::default()
        .u64("epoch", ack.epoch)
        .u64("acked_seq", ack.acked_seq)
        .list("gaps", gaps)
        .u64("max_seq", ack.max_seq)
        .done()
}

fn summary(summary: &Summary) -> Json {
    Object::default()
        .u64("epoch", summary.epoch)
        .u64("sent_max_seq", summary.sent_max_seq)
        .object("received", summary.received.as_ref().map(ack))
        .done()
}

/// A field with one of the names of an enum, which the default has none of.
fn part(part: i32) -> Option<Json> {
    let part = FilePart::try_from(part).expect("a known part");
    (part != FilePart::Unspecified).then(|| json!(part.as_str_name()))
}

fn to_json(frame: &Frame) -> Json {
    let (name, value) = match frame.body.as_ref().expect("a body") {
        Body::Hello(h) => (
            "hello",
            Object::default()
                .u32("protocol_version", h.protocol_version)
                .text("session_id", &h.session_id)
                .u64("epoch", h.epoch)
                .object("policy", h.policy.as_ref().map(policy))
                .object(
                    "relay_file_limit",
                    h.relay_file_limit.map(|limit| json!(limit.to_string())),
                )
                .object("summary", h.summary.as_ref().map(summary))
                .done(),
        ),
        Body::Msg(m) => {
            let kind = MsgKind::try_from(m.kind).expect("a known kind");
            let mut object = Object::default()
                .text("message_id", &m.message_id)
                .u64("seq", m.seq)
                .u64("epoch", m.epoch)
                .u64("clock", m.clock);
            if kind != MsgKind::Unspecified {
                object = object.text("kind", kind.as_str_name());
            }
            (
                "msg",
                object.bytes("body", &m.body).text("reply_to", &m.reply_to).done(),
            )
        }
        Body::Ack(a) => ("ack", ack(a)),
        Body::Summary(s) => ("summary", summary(s)),
        Body::Recall(r) => (
            "recall",
            Object::default()
                .text("message_id", &r.message_id)
                .u64("seq", r.seq)
                .u64("epoch", r.epoch)
                .u64("clock", r.clock)
                .u64("message_seq", r.message_seq)
                .done(),
        ),
        Body::Policy(p) => ("policy", policy(p)),
        Body::FileGet(f) => (
            "file_get",
            Object::default()
                .text("message_id", &f.message_id)
                .object("part", part(f.part))
                .u64("offset", f.offset)
                .done(),
        ),
        Body::FileChunk(f) => (
            "file_chunk",
            Object::default()
                .text("message_id", &f.message_id)
                .object("part", part(f.part))
                .u64("offset", f.offset)
                .bytes("data", &f.data)
                .done(),
        ),
        Body::FileStop(f) => (
            "file_stop",
            Object::default()
                .text("message_id", &f.message_id)
                .object("part", part(f.part))
                .bool("gone", f.gone)
                .done(),
        ),
        Body::FilesTaken(f) => ("files_taken", Object::default().u64("frames", f.frames).done()),
        Body::Ping(p) => ("ping", Object::default().u64("nonce", p.nonce).done()),
        Body::Pong(p) => ("pong", Object::default().u64("nonce", p.nonce).done()),
        Body::Bye(b) => ("bye", Object::default().text("reason", &b.reason).done()),
    };
    json!({ name: value })
}

#[test]
fn frames_encode_and_decode_like_the_reference() {
    let data = load("p2p/frames.json");
    let frames = data["frames"].as_array().unwrap();
    // One case at least for every kind of body.
    let mut kinds: Vec<String> = frames
        .iter()
        .map(|case| case["frame"].as_object().unwrap().keys().next().unwrap().clone())
        .collect();
    kinds.sort();
    kinds.dedup();
    assert_eq!(kinds.len(), 13, "{kinds:?}");
    for case in frames {
        let id = case["id"].as_str().unwrap();
        let bytes = unhex(case["bytes_hex"].as_str().unwrap());
        let frame = Frame::decode(bytes.as_slice()).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(to_json(&frame), case["frame"], "{id}");
        assert_eq!(frame.encode_to_vec(), bytes, "{id}");
        // The helpers of the frame module agree.
        let body = decode(&bytes).unwrap();
        assert_eq!(encode(body), bytes, "{id}");
    }
}

#[test]
fn unknown_fields_are_skipped_and_unreadable_frames_refused() {
    let data = load("p2p/frames.json");
    for case in data["decode"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let bytes = unhex(case["bytes_hex"].as_str().unwrap());
        match case.get("result").and_then(Json::as_str) {
            None => {
                let frame = Frame::decode(bytes.as_slice()).unwrap();
                assert_eq!(to_json(&frame), case["frame"], "{id}");
                assert!(decode(&bytes).is_ok(), "{id}");
            }
            Some("no-body") => {
                assert_eq!(Frame::decode(bytes.as_slice()).unwrap().body, None, "{id}");
                assert!(decode(&bytes).is_err(), "{id}");
            }
            Some("malformed") => {
                assert!(Frame::decode(bytes.as_slice()).is_err(), "{id}");
                assert!(decode(&bytes).is_err(), "{id}");
            }
            Some(other) => panic!("{id}: unknown result {other}"),
        }
    }
}
