# SPDX-License-Identifier: AGPL-3.0-only
"""WP5's test vector files: contracts/testvectors/p2p/.

generate.py picks up GENERATORS from here. The expected outputs come from
session_ref.py (the handshake) and frames_ref.py (the frames); the cases are
listed below. Every key, nonce, account and address is a public test value,
never to be used for anything real.
"""

from __future__ import annotations

import base64
import copy
import hashlib
import json
from typing import Any

from generate import vector_file
from wp5 import frames_ref as fref
from wp5 import session_ref as sref

SPEC = "docs/protocol/wp5-session.md"
T0 = 1797465600000  # 2026-12-17T00:00:00Z
MAX_JSON_INT = 2**53 - 1
ROOM = "!pR7tY1uI3oP5aS7dF9gH1jK3lZ5xC7vB9nM1qW3eR5t"
SESSION = "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e"
OFFERER = "@uavoakkg7ukj2yunv:hs1.usir.test"
ANSWERER = "@k7i74pbfe7w2cfamlxltam6cp77nysjkf:hs2.usir.test"
MESSAGE_IDS = [
    "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f01",
    "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f02",
]


def test_bytes(label: str, length: int = 32) -> bytes:
    return hashlib.sha256(f"usir test vector: {label}".encode()).digest()[:length]


# ---------------------------------------------------------------------------
# p2p/handshake.json

WEBRTC = {
    "kind": "webrtc",
    "room_id": ROOM,
    "session_id": SESSION,
    "offerer": {
        "user_id": OFFERER,
        "device_id": "QWERTYUIOP",
        "fingerprint": sref.fingerprint_to_sdp(test_bytes("offerer dtls certificate")),
    },
    "answerer": {
        "user_id": ANSWERER,
        "device_id": "ASDFGHJKLZ",
        "fingerprint": sref.fingerprint_to_sdp(test_bytes("answerer dtls certificate")),
    },
    "offer_nonce_hex": test_bytes("offer nonce").hex(),
    "answer_nonce_hex": test_bytes("answer nonce").hex(),
}

LOCAL_STATIC = test_bytes("p2p local listening static key")

LOCAL = {
    "kind": "local",
    "user_id": OFFERER,
    "device_id": "NEWPHONE01",
    "public_key_hex": sref.public_key(LOCAL_STATIC).hex(),
    "addresses": ["192.168.1.23:40001", "[fd12:3456:789a::23]:40001"],
    "key_hex": test_bytes("migration one-time key").hex(),
}

SESSIONS = {"webrtc": WEBRTC, "local": LOCAL}
STATICS = {"webrtc": None, "local": LOCAL_STATIC}


def _ephemeral(session: str, side: str) -> bytes:
    return test_bytes(f"p2p {session} {side} ephemeral")


def _sides(name: str, initiator_binding: dict[str, Any] | None = None) -> tuple[sref.Handshake, sref.Handshake]:
    return sref.sides(
        SESSIONS[name], _ephemeral(name, "initiator"), _ephemeral(name, "responder"), STATICS[name], initiator_binding
    )


def _changed(binding: dict[str, Any], path: tuple[Any, ...], value: Any) -> dict[str, Any]:
    out = copy.deepcopy(binding)
    target = out
    for key in path[:-1]:
        target = target[key]
    target[path[-1]] = value
    return out


def _swapped(binding: dict[str, Any], a: str, b: str) -> dict[str, Any]:
    out = copy.deepcopy(binding)
    out[a], out[b] = out[b], out[a]
    return out


OTHER_FINGERPRINT = sref.fingerprint_to_sdp(test_bytes("another dtls certificate"))

# (id, session, the side whose view differs, that view, note). On WebRTC channels the
# responder's view differs; on face-to-face channels the dialing phone read another
# QR code than the one the listening phone shows.
MISMATCHES: list[tuple[str, str, str, dict[str, Any], str]] = [
    ("room", "webrtc", "responder", _changed(WEBRTC, ("room_id",), "!aB3cD5eF7gH9iJ1kL3mN5oP7qR9sT1uV3wX5yZ7aB9c"),
     "another direct chat"),
    ("session", "webrtc", "responder", _changed(WEBRTC, ("session_id",), "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0f"),
     "another signaling session"),
    ("offerer-account", "webrtc", "responder", _changed(WEBRTC, ("offerer", "user_id"), "@uaaaaaaaaaaaaaaaa:hs1.usir.test"),
     ""),
    ("offerer-device", "webrtc", "responder", _changed(WEBRTC, ("offerer", "device_id"), "ZXCVBNMQWE"), ""),
    ("offerer-fingerprint", "webrtc", "responder", _changed(WEBRTC, ("offerer", "fingerprint"), OTHER_FINGERPRINT),
     "someone else terminated the offerer's DTLS connection"),
    ("answerer-account", "webrtc", "responder",
     _changed(WEBRTC, ("answerer", "user_id"), "@uaaaaaaaaaaaaaaaa:hs2.usir.test"), ""),
    ("answerer-device", "webrtc", "responder", _changed(WEBRTC, ("answerer", "device_id"), "ZXCVBNMQWE"), ""),
    ("answerer-fingerprint", "webrtc", "responder", _changed(WEBRTC, ("answerer", "fingerprint"), OTHER_FINGERPRINT),
     "someone else terminated the answerer's DTLS connection"),
    ("offer-nonce", "webrtc", "responder", _changed(WEBRTC, ("offer_nonce_hex",), test_bytes("another nonce").hex()), ""),
    ("answer-nonce", "webrtc", "responder", _changed(WEBRTC, ("answer_nonce_hex",), test_bytes("another nonce").hex()), ""),
    ("nonces-swapped", "webrtc", "responder", _swapped(WEBRTC, "offer_nonce_hex", "answer_nonce_hex"),
     "the order of the nonces counts"),
    ("roles-swapped", "webrtc", "responder", _swapped(WEBRTC, "offerer", "answerer"), "both sides think they answered"),
    ("local-account", "local", "initiator", _changed(LOCAL, ("user_id",), "@uaaaaaaaaaaaaaaaa:hs1.usir.test"), ""),
    ("local-device", "local", "initiator", _changed(LOCAL, ("device_id",), "OLDPHONE01"), ""),
    ("local-public-key", "local", "initiator",
     _changed(LOCAL, ("public_key_hex",), sref.public_key(test_bytes("another static key")).hex()),
     "a QR code with someone else's key: only the holder of the private key completes the handshake"),
    ("local-address", "local", "initiator", _changed(LOCAL, ("addresses", 0), "192.168.1.24:40001"), ""),
    ("local-address-order", "local", "initiator", _changed(LOCAL, ("addresses",), list(reversed(LOCAL["addresses"]))), ""),
    ("local-port", "local", "initiator", _changed(LOCAL, ("addresses", 1), "[fd12:3456:789a::23]:40002"), ""),
    ("local-key", "local", "initiator", _changed(LOCAL, ("key_hex",), test_bytes("another one-time key").hex()),
     "a stale or guessed QR code"),
]


def _flip_last_bit(data: bytes) -> bytes:
    return data[:-1] + bytes([data[-1] ^ 1])


def _flip_first_bit(data: bytes) -> bytes:
    return bytes([data[0] ^ 1]) + data[1:]


def _transport_frames() -> list[tuple[str, bytes]]:
    """Frames sent after the handshake, in order: real Hello frames first."""
    hello = {
        "protocol_version": 1,
        "session_id": SESSION,
        "epoch": T0,
        "policy": {"never_server": False, "hide_ip": False, "clock": T0},
        "relay_file_limit": 100 * 1024 * 1024,
        "summary": {"epoch": T0},
    }
    return [
        ("initiator", fref.encode({"hello": hello})),
        ("responder", fref.encode({"hello": {**hello, "epoch": T0 + 7}})),
        ("initiator", b""),
        ("initiator", bytes(range(256)) * 4),
        ("responder", fref.encode({"ping": {"nonce": 7}})),
    ]


def _file_frames() -> list[tuple[str, bytes]]:
    """Frames on the data channel for files, in order. Their contents do not matter here."""
    return [
        ("initiator", bytes(range(256)) * 4),
        ("responder", b""),
        ("initiator", test_bytes("p2p files second frame")),
    ]


def _encrypted(run: dict[str, Any], frames: list[tuple[str, bytes]], first: int) -> list[dict[str, Any]]:
    """The messages that carry the frames. Each direction counts its nonces from `first`."""
    out = []
    sent = {"initiator": first, "responder": first}
    for side, frame in frames:
        send, _ = run[side]
        nonce = sent[side]
        sent[side] += 1
        message = send.encrypt_at(nonce, frame)
        out.append({"from": side, "nonce": nonce, "frame_hex": frame.hex(), "message_hex": message.hex()})
    return out


def _session_case(name: str) -> tuple[dict[str, Any], dict[str, Any]]:
    binding = SESSIONS[name]
    e_i, e_r = _ephemeral(name, "initiator"), _ephemeral(name, "responder")
    run = sref.run(binding, e_i, e_r, STATICS[name])
    case: dict[str, Any] = {
        "id": name,
        "protocol": sref.PROTOCOL_NAMES[name].decode(),
        "binding": binding,
        "prologue_hex": run["prologue"].hex(),
        "psk_hex": run["psk"].hex(),
    }
    if STATICS[name] is not None:
        case["responder_static_hex"] = STATICS[name].hex()
    case.update(
        {
            "initiator_ephemeral_hex": e_i.hex(),
            "responder_ephemeral_hex": e_r.hex(),
            "initiator_ephemeral_public_hex": sref.public_key(e_i).hex(),
            "responder_ephemeral_public_hex": sref.public_key(e_r).hex(),
            "messages_hex": [m.hex() for m in run["messages"]],
            "handshake_hash_hex": run["hash"].hex(),
            "transport": _encrypted(run, _transport_frames(), 0),
        }
    )
    if name == "webrtc":
        files = _encrypted(run, _file_frames(), sref.FILES_NONCE)
        case["files"] = [{**message, "nonce": str(message["nonce"])} for message in files]
    return case, run


def _rejections(name: str, run: dict[str, Any]) -> list[dict[str, Any]]:
    m1, m2 = run["messages"]

    def with_payload(initiator: bool) -> bytes:
        i, r = _sides(name)
        first = i.write_message(b"\x01" if initiator else b"")
        if initiator:
            return first
        r.read_message(first)
        return r.write_message(b"\x01")

    i_send, _ = run["initiator"]
    first_message = i_send.encrypt_at(0, _transport_frames()[0][1])
    cases = [
        ("message-1-changed", "responder", "message-1", None, _flip_last_bit(m1), "a bit of the tag"),
        ("message-1-key-changed", "responder", "message-1", None, _flip_first_bit(m1), "a bit of the ephemeral key"),
        ("message-1-with-payload", "responder", "message-1", None, with_payload(True),
         "authenticates, but version 1 has no payload"),
        ("message-1-short", "responder", "message-1", None, m1[:-1], ""),
        ("message-1-long", "responder", "message-1", None, m1 + b"\x00", ""),
        ("message-2-changed", "initiator", "message-2", None, _flip_last_bit(m2), ""),
        ("message-2-key-changed", "initiator", "message-2", None, _flip_first_bit(m2), ""),
        ("message-2-with-payload", "initiator", "message-2", None, with_payload(False), ""),
        ("message-2-replayed-message-1", "initiator", "message-2", None, m1, "the initiator's own message back"),
        ("transport-changed", "responder", "transport", 0, _flip_last_bit(first_message), ""),
        ("transport-replayed", "responder", "transport", 1, first_message, "the first message again, as the second"),
        ("transport-reflected", "initiator", "transport", 0, first_message, "the initiator's own message back"),
        ("transport-too-short", "responder", "transport", 0, first_message[: sref.TAGLEN - 1], "shorter than a tag"),
    ]
    if name == "webrtc":
        file_message = i_send.encrypt_at(sref.FILES_NONCE, _file_frames()[0][1])
        cases += [
            ("transport-from-the-files-channel", "responder", "transport", 0, file_message,
             "the first message of the channel for files, moved to the other"),
            ("files-from-the-other-channel", "responder", "files", str(sref.FILES_NONCE), first_message,
             "the first message of the other channel, moved to the one for files"),
        ]
    out = []
    for case_id, to, stage, nonce, message, note in cases:
        case: dict[str, Any] = {"id": f"{name}-{case_id}", "session": name, "to": to, "stage": stage}
        if nonce is not None:
            case["nonce"] = nonce
        case["message_hex"] = message.hex()
        if note:
            case["note"] = note
        case["result"] = "rejected"
        _check_rejected(name, case, run)
        out.append(case)
    return out


def _check_rejected(name: str, case: dict[str, Any], run: dict[str, Any]) -> None:
    """The reference agrees that the message fails."""
    message = bytes.fromhex(case["message_hex"])
    initiator, responder = _sides(name)
    try:
        if case["stage"] == "message-1":
            responder.read_message(message)
        elif case["stage"] == "message-2":
            initiator.write_message()
            initiator.read_message(message)
        else:
            _, receive = run[case["to"]]
            if receive.decrypt_at(int(case["nonce"]), message) is None:
                return
    except sref.HandshakeFailed:
        return
    raise AssertionError(f"{case['id']} was accepted")


def p2p_handshake() -> dict[str, Any]:
    sessions, rejections = [], []
    for name in SESSIONS:
        case, run = _session_case(name)
        sessions.append(case)
        rejections += _rejections(name, run)
    mismatches = []
    for case_id, name, side, view, note in MISMATCHES:
        initiator_binding = view if side == "initiator" else SESSIONS[name]
        responder_binding = view if side == "responder" else SESSIONS[name]
        e_i, e_r = _ephemeral(name, "initiator"), _ephemeral(name, "responder")
        initiator, _ = sref.sides(initiator_binding, e_i, e_r, STATICS[name])
        _, responder = sref.sides(responder_binding, e_i, e_r, STATICS[name])
        m1 = initiator.write_message()
        try:
            responder.read_message(m1)
            raise AssertionError(f"{case_id}: the responder accepted message 1")
        except sref.HandshakeFailed:
            pass
        case = {
            "id": case_id,
            "session": name,
            "initiator_binding": initiator_binding,
            "responder_binding": responder_binding,
            "initiator_prologue_hex": sref.prologue(initiator_binding).hex(),
            "responder_prologue_hex": sref.prologue(responder_binding).hex(),
            "initiator_psk_hex": sref.psk(initiator_binding).hex(),
            "responder_psk_hex": sref.psk(responder_binding).hex(),
            "message_1_hex": m1.hex(),
        }
        if note:
            case["note"] = note
        case["result"] = "rejected"
        mismatches.append(case)
    return vector_file(
        "p2p/handshake",
        SPEC,
        "The handshake on every direct-connection channel and the encryption of the frames after "
        "it. sessions: both sides with the same binding, with fixed ephemeral private keys (and on "
        "the face-to-face channel the listening phone's static private key); an implementation "
        "that uses them must produce the prologue, the pre-shared key, both handshake messages, the "
        "handshake hash and every transport message, and read them back. transport: the messages "
        "after the handshake on the channel that it ran on; their nonces count the messages of one "
        "direction from 0. files: those on the data channel for files, which only a WebRTC channel "
        "has; their nonces count from 2^63 and are decimal strings, since not every JSON reader "
        "keeps such numbers exact. mismatches: the two sides' bindings differ in one part; the "
        "responder must reject message 1. rejections: changed, malformed, replayed or misplaced "
        "messages that the receiving side must reject; the stage names the channel.",
        protocol_version=sref.PROTOCOL_VERSION,
        sessions=sessions,
        mismatches=mismatches,
        rejections=rejections,
    )


# ---------------------------------------------------------------------------
# p2p/frames.json


def _body(content: dict[str, Any]) -> str:
    """A Matrix-style message content as the bytes of Msg.body, in proto3 JSON (base64)."""
    return base64.b64encode(json.dumps(content, ensure_ascii=False, separators=(",", ":")).encode()).decode()


FRAMES: list[tuple[str, str, dict[str, Any]]] = [
    ("hello", "Both sides send it first after the handshake.", {
        "hello": {
            "protocol_version": 1,
            "session_id": SESSION,
            "epoch": T0,
            "policy": {"never_server": True, "hide_ip": True, "clock": T0 - 60_000},
            "relay_file_limit": 100 * 1024 * 1024,
            "summary": {
                "epoch": T0,
                "sent_max_seq": 3,
                "received": {"epoch": T0 - 86_400_000, "acked_seq": 5, "gaps": [{"first": 6, "last": 6}], "max_seq": 7},
            },
        }
    }),
    ("hello-first-contact", "Nothing sent or received yet: zeros and empty fields are left out.", {
        "hello": {"protocol_version": 1, "session_id": SESSION, "epoch": T0, "policy": {}, "summary": {"epoch": T0}}
    }),
    ("hello-messages-only", "The sender's relay takes no files. Without a relay the limit would be left out.", {
        "hello": {
            "protocol_version": 1,
            "session_id": SESSION,
            "epoch": T0,
            "policy": {},
            "relay_file_limit": 0,
            "summary": {"epoch": T0},
        }
    }),
    ("msg-text-reply", "", {
        "msg": {
            "message_id": MESSAGE_IDS[1],
            "seq": 2,
            "epoch": T0,
            "clock": T0 + 1_500,
            "kind": "MSG_KIND_TEXT",
            "body": _body({"msgtype": "m.text", "body": "你好，这是一条测试消息"}),
            "reply_to": MESSAGE_IDS[0],
        }
    }),
    ("msg-image", "", {
        "msg": {
            "message_id": MESSAGE_IDS[0],
            "seq": 1,
            "epoch": T0,
            "clock": T0,
            "kind": "MSG_KIND_IMAGE",
            "body": _body({"msgtype": "m.image", "body": "photo.jpg", "info": {"mimetype": "image/jpeg", "size": 1024}}),
        }
    }),
    ("msg-largest-numbers", "Epochs, sequence numbers and clocks stay within 2^53 - 1 (JSON on the server path).", {
        "msg": {
            "message_id": MESSAGE_IDS[0],
            "seq": MAX_JSON_INT,
            "epoch": MAX_JSON_INT,
            "clock": MAX_JSON_INT,
            "kind": "MSG_KIND_FILE",
            "body": _body({"msgtype": "m.file", "body": "notes.pdf"}),
        }
    }),
    ("ack-with-gaps", "", {
        "ack": {"epoch": T0, "acked_seq": 41, "gaps": [{"first": 43, "last": 44}, {"first": 47, "last": 47}], "max_seq": 49}
    }),
    ("ack-nothing-received", "", {"ack": {"epoch": T0}}),
    ("summary", "", {
        "summary": {"epoch": T0 + 7, "sent_max_seq": 12, "received": {"epoch": T0, "acked_seq": 49, "max_seq": 49}}
    }),
    ("recall", "The message has the number 2 in the same epoch; the recall has its own.", {
        "recall": {"message_id": MESSAGE_IDS[0], "seq": 4, "epoch": T0, "clock": T0 + 1_500, "message_seq": 2}
    }),
    ("recall-in-a-later-epoch", "The message has no number in this epoch: message_seq is left out.", {
        "recall": {"message_id": MESSAGE_IDS[0], "seq": 1, "epoch": T0 + 86_400_000, "clock": T0 + 1_500}
    }),
    ("policy", "", {"policy": {"never_server": True, "hide_ip": False, "clock": T0 + 60_000}}),
    ("file-get", "The whole file of the message, from its beginning: offset is left out.", {
        "file_get": {"message_id": MESSAGE_IDS[1], "part": "FILE_PART_WHOLE"}
    }),
    ("file-get-resume", "A channel broke: the file goes on from byte 3 GiB.", {
        "file_get": {"message_id": MESSAGE_IDS[1], "part": "FILE_PART_WHOLE", "offset": 3 * 1024 * 1024 * 1024}
    }),
    ("file-chunk", "On the channel for files. Its last piece can be as short as this one.", {
        "file_chunk": {
            "message_id": MESSAGE_IDS[1],
            "part": "FILE_PART_SMALL",
            "offset": 16_384,
            "data": base64.b64encode(test_bytes("file contents")).decode(),
        }
    }),
    ("file-stop", "The one who asked does not want it now.", {
        "file_stop": {"message_id": MESSAGE_IDS[1], "part": "FILE_PART_WHOLE"}
    }),
    ("file-stop-gone", "The one who has the message has the file no more.", {
        "file_stop": {"message_id": MESSAGE_IDS[1], "part": "FILE_PART_WHOLE", "gone": True}
    }),
    ("files-taken", "", {"files_taken": {"frames": 32}}),
    ("ping-largest-nonce", "", {"ping": {"nonce": 2**64 - 1}}),
    ("pong", "", {"pong": {"nonce": 1}}),
    ("bye", "", {"bye": {"reason": "closing"}}),
]


def _frames_decode() -> list[dict[str, Any]]:
    ping = bytes.fromhex(fref.encode({"ping": {"nonce": 7}}).hex())
    # Field 99 (varint 1) after the body, and field 9 (varint 1) inside the Ping.
    unknown_outer = ping + bytes([0x98, 0x06, 0x01])
    inner = bytes([0x08, 0x07, 0x48, 0x01])
    unknown_inner = bytes([0x5A, len(inner)]) + inner
    newer_body = bytes([0xA2, 0x06, 0x00])  # field 100, empty: a body this version does not know
    cases = [
        ("unknown-field-after-the-body", unknown_outer, "skipped"),
        ("unknown-field-inside-the-body", unknown_inner, "skipped"),
        ("body-of-a-newer-version", newer_body, "no-body"),
        ("empty", b"", "no-body"),
        ("truncated", ping[:-1], "malformed"),
        ("length-beyond-the-end", bytes([0x5A, 0x05, 0x08, 0x07]), "malformed"),
    ]
    out = []
    for case_id, data, result in cases:
        case: dict[str, Any] = {"id": case_id, "bytes_hex": data.hex()}
        if result == "skipped":
            case["frame"] = fref.decode(data)
            assert case["frame"] == fref.decode(ping), case_id
        else:
            case["result"] = result
        out.append(case)
    return out


def p2p_frames() -> dict[str, Any]:
    frames = []
    for case_id, note, frame in FRAMES:
        data = fref.encode(frame)
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case["frame"] = fref.decode(data)
        case["bytes_hex"] = data.hex()
        frames.append(case)
    return vector_file(
        "p2p/frames",
        SPEC,
        "The frames of the two channels (contracts/proto/usir/p2p/v1/frame.proto), each the "
        "plaintext of one transport message. frames: a frame in the proto3 JSON mapping (field "
        "names as in the .proto, 64-bit numbers as strings, bytes in standard base64, enums by "
        "name, default values left out) and its bytes; encoding the frame must give the bytes, "
        "with fields in field-number order, and decoding the bytes must give the frame. decode: "
        "bytes to read. Unknown fields are skipped; a frame with no body this version knows is "
        "skipped by the receiver (result no-body), and so is one it cannot read (result malformed).",
        proto="contracts/proto/usir/p2p/v1/frame.proto",
        frames=frames,
        decode=_frames_decode(),
    )


GENERATORS = {
    "p2p/handshake.json": p2p_handshake,
    "p2p/frames.json": p2p_frames,
}
