# SPDX-License-Identifier: AGPL-3.0-only
"""Independent checks of WP5's C5 test vectors (contracts/testvectors/p2p/).

tools/testvectors/wp5/session_ref.py and frames_ref.py produce these vectors with
`cryptography` and the protobuf runtime. The tests here work them out another way:
a second Noise implementation on libsodium (PyNaCl), written from the Noise
specification and docs/protocol/wp5-session.md, HKDF from `cryptography`, and a
protobuf wire reader written from frame.proto.
"""

import base64
import hashlib
import hmac
import ipaddress
import json
import struct
from pathlib import Path
from typing import Any

import nacl.bindings as sodium
import pytest
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from nacl.exceptions import CryptoError

ROOT = Path(__file__).resolve().parents[2]
VECTORS = ROOT / "contracts" / "testvectors"

CHECKED_FILES = ["p2p/handshake.json", "p2p/frames.json"]

NAMES = {"webrtc": b"Noise_NNpsk0_25519_ChaChaPoly_SHA256", "local": b"Noise_NKpsk0_25519_ChaChaPoly_SHA256"}


def _load(rel: str) -> dict:
    data = json.loads((VECTORS / rel).read_text(encoding="utf-8"))
    assert data["format"] == "usir-testvectors-v1"
    assert data["spec"] == "docs/protocol/wp5-session.md"
    return data


# ---------------------------------------------------------------------------
# The binding, from the protocol document


def _lv(data: bytes) -> bytes:
    assert len(data) < 65536
    return len(data).to_bytes(2, "big") + data


def _address(text: str) -> bytes:
    host, port = text.rsplit(":", 1)
    ip = ipaddress.ip_address(host.strip("[]"))
    return bytes([ip.version]) + ip.packed + int(port).to_bytes(2, "big")


def _prologue(b: dict[str, Any]) -> bytes:
    out = b"usir.p2p" + (1).to_bytes(4, "big")
    if b["kind"] == "webrtc":
        parts = [b"webrtc", b["room_id"].encode(), b["session_id"].encode()]
        for side in ("offerer", "answerer"):
            algorithm, digest = b[side]["fingerprint"].split(" ")
            assert algorithm == "sha-256"
            parts += [b[side]["user_id"].encode(), b[side]["device_id"].encode(), b"sha-256", bytes.fromhex(digest.replace(":", ""))]
    else:
        parts = [b"local", b["user_id"].encode(), b["device_id"].encode(), bytes.fromhex(b["public_key_hex"])]
        parts.append(b"".join(_address(a) for a in b["addresses"]))
    return out + b"".join(_lv(p) for p in parts)


def _psk(b: dict[str, Any]) -> bytes:
    if b["kind"] == "webrtc":
        ikm, info = bytes.fromhex(b["offer_nonce_hex"]) + bytes.fromhex(b["answer_nonce_hex"]), b"usir.p2p psk webrtc"
    else:
        ikm, info = bytes.fromhex(b["key_hex"]), b"usir.p2p psk local"
    return HKDF(algorithm=hashes.SHA256(), length=32, salt=None, info=info).derive(ikm)


# ---------------------------------------------------------------------------
# A second Noise, on libsodium


class Rejected(Exception):
    pass


def _seal(key: bytes, n: int, ad: bytes, plaintext: bytes) -> bytes:
    return sodium.crypto_aead_chacha20poly1305_ietf_encrypt(plaintext, ad, bytes(4) + n.to_bytes(8, "little"), key)


def _open(key: bytes, n: int, ad: bytes, ciphertext: bytes) -> bytes:
    if len(ciphertext) < 16:
        raise Rejected("shorter than a tag")
    try:
        return sodium.crypto_aead_chacha20poly1305_ietf_decrypt(ciphertext, ad, bytes(4) + n.to_bytes(8, "little"), key)
    except CryptoError as e:
        raise Rejected from e


def _kdf(ck: bytes, ikm: bytes) -> list[bytes]:
    prk = hmac.new(ck, ikm, hashlib.sha256).digest()
    outs, prev = [], b""
    for i in (1, 2, 3):
        prev = hmac.new(prk, prev + bytes([i]), hashlib.sha256).digest()
        outs.append(prev)
    return outs


class Side:
    def __init__(self, kind: str, initiator: bool, b: dict[str, Any], e: bytes, s: bytes | None = None):
        self.initiator, self.e, self.s = initiator, e, s
        self.h = hashlib.sha256(NAMES[kind]).digest()
        self.ck, self.k, self.n = self.h, None, 0
        self._mix_hash(_prologue(b))
        self.rs = None
        if kind == "local":
            self.rs = bytes.fromhex(b["public_key_hex"]) if initiator else sodium.crypto_scalarmult_base(s)
            self._mix_hash(self.rs)
        self.psk = _psk(b)

    def _mix_hash(self, data: bytes) -> None:
        self.h = hashlib.sha256(self.h + data).digest()

    def _mix_key(self, ikm: bytes) -> None:
        self.ck, self.k = _kdf(self.ck, ikm)[:2]
        self.n = 0

    def _psk_token(self) -> None:
        self.ck, temp_h, self.k = _kdf(self.ck, self.psk)
        self._mix_hash(temp_h)
        self.n = 0

    def _e(self, public: bytes) -> None:
        self._mix_hash(public)
        self._mix_key(public)

    def _payload_out(self) -> bytes:
        c = _seal(self.k, self.n, self.h, b"")
        self._mix_hash(c)
        return c

    def _payload_in(self, c: bytes) -> None:
        if _open(self.k, self.n, self.h, c) != b"":
            raise Rejected("payload")
        self._mix_hash(c)

    def message_1(self) -> bytes:
        self._psk_token()
        e_pub = sodium.crypto_scalarmult_base(self.e)
        self._e(e_pub)
        if self.rs is not None:
            self._mix_key(sodium.crypto_scalarmult(self.e, self.rs))
        return e_pub + self._payload_out()

    def read_1(self, m: bytes) -> None:
        if len(m) != 48:
            raise Rejected("length")
        self._psk_token()
        self.re = m[:32]
        self._e(self.re)
        if self.s is not None:
            self._mix_key(sodium.crypto_scalarmult(self.s, self.re))
        self._payload_in(m[32:])

    def message_2(self) -> bytes:
        e_pub = sodium.crypto_scalarmult_base(self.e)
        self._e(e_pub)
        self._mix_key(sodium.crypto_scalarmult(self.e, self.re))
        return e_pub + self._payload_out()

    def read_2(self, m: bytes) -> None:
        if len(m) != 48:
            raise Rejected("length")
        self._e(m[:32])
        self._mix_key(sodium.crypto_scalarmult(self.e, m[:32]))
        self._payload_in(m[32:])

    def keys(self) -> tuple[bytes, bytes]:
        """(sending, receiving)."""
        k1, k2 = _kdf(self.ck, b"")[:2]
        return (k1, k2) if self.initiator else (k2, k1)


def _session_sides(case: dict[str, Any], mine: dict | None = None, theirs: dict | None = None) -> tuple[Side, Side]:
    kind = case["binding"]["kind"]
    s = bytes.fromhex(case["responder_static_hex"]) if "responder_static_hex" in case else None
    i = Side(kind, True, mine or case["binding"], bytes.fromhex(case["initiator_ephemeral_hex"]))
    r = Side(kind, False, theirs or case["binding"], bytes.fromhex(case["responder_ephemeral_hex"]), s)
    return i, r


HANDSHAKE = _load("p2p/handshake.json")
SESSIONS = {case["id"]: case for case in HANDSHAKE["sessions"]}


@pytest.mark.parametrize("case", HANDSHAKE["sessions"], ids=lambda c: c["id"])
def test_sessions(case: dict[str, Any]) -> None:
    assert case["protocol"] == NAMES[case["binding"]["kind"]].decode()
    assert _prologue(case["binding"]).hex() == case["prologue_hex"]
    assert _psk(case["binding"]).hex() == case["psk_hex"]
    i, r = _session_sides(case)
    m1 = i.message_1()
    assert [m1.hex()] == case["messages_hex"][:1]
    r.read_1(m1)
    m2 = r.message_2()
    assert m2.hex() == case["messages_hex"][1]
    i.read_2(m2)
    assert i.h == r.h
    assert i.h.hex() == case["handshake_hash_hex"]
    sides = {"initiator": (i.keys(), r.keys()), "responder": (r.keys(), i.keys())}
    # Only a WebRTC channel has one for files; its nonces are decimal strings.
    assert ("files" in case) == (case["id"] == "webrtc")
    files = [{**message, "nonce": int(message["nonce"])} for message in case.get("files", [])]
    for messages, first in ((case["transport"], 0), (files, 2**63)):
        counts = {"initiator": first, "responder": first}
        for message in messages:
            (send, _), (_, receive) = sides[message["from"]]
            assert message["nonce"] == counts[message["from"]]
            counts[message["from"]] += 1
            frame, wire = bytes.fromhex(message["frame_hex"]), bytes.fromhex(message["message_hex"])
            assert _seal(send, message["nonce"], b"", frame) == wire
            assert _open(receive, message["nonce"], b"", wire) == frame


def test_every_bound_part_has_a_mismatch() -> None:
    ids = {case["id"] for case in HANDSHAKE["mismatches"]}
    for part in ("room", "session", "offer-nonce", "answer-nonce", "nonces-swapped", "roles-swapped"):
        assert part in ids
    for side in ("offerer", "answerer"):
        for part in ("account", "device", "fingerprint"):
            assert f"{side}-{part}" in ids
    for part in ("account", "device", "public-key", "address", "address-order", "port", "key"):
        assert f"local-{part}" in ids


@pytest.mark.parametrize("case", HANDSHAKE["mismatches"], ids=lambda c: c["id"])
def test_mismatches(case: dict[str, Any]) -> None:
    session = SESSIONS[case["session"]]
    mine, theirs = case["initiator_binding"], case["responder_binding"]
    assert mine != theirs
    for side, binding in (("initiator", mine), ("responder", theirs)):
        assert _prologue(binding).hex() == case[f"{side}_prologue_hex"]
        assert _psk(binding).hex() == case[f"{side}_psk_hex"]
    i, r = _session_sides(session, mine, theirs)
    m1 = i.message_1()
    assert m1.hex() == case["message_1_hex"]
    with pytest.raises(Rejected):
        r.read_1(m1)


@pytest.mark.parametrize("case", HANDSHAKE["rejections"], ids=lambda c: c["id"])
def test_rejections(case: dict[str, Any]) -> None:
    session = SESSIONS[case["session"]]
    message = bytes.fromhex(case["message_hex"])
    i, r = _session_sides(session)
    if case["stage"] == "message-1":
        with pytest.raises(Rejected):
            r.read_1(message)
        return
    m1 = i.message_1()
    r.read_1(m1)
    m2 = r.message_2()
    if case["stage"] == "message-2":
        with pytest.raises(Rejected):
            i.read_2(message)
        return
    i.read_2(m2)
    receiver = i if case["to"] == "initiator" else r
    _, receive = receiver.keys()
    nonce = {"transport": case["nonce"], "files": int(case["nonce"])}[case["stage"]]
    with pytest.raises(Rejected):
        _open(receive, nonce, b"", message)


def test_a_message_moved_between_the_channels_is_rejected() -> None:
    (session,) = (case for case in HANDSHAKE["sessions"] if "files" in case)
    moved = {case["message_hex"]: case for case in HANDSHAKE["rejections"] if case["stage"] in ("transport", "files")}
    assert moved[session["files"][0]["message_hex"]]["stage"] == "transport"
    first = session["transport"][0]["message_hex"]
    cases = [case for case in HANDSHAKE["rejections"] if case["message_hex"] == first and case["stage"] == "files"]
    assert [case["nonce"] for case in cases] == [session["files"][0]["nonce"]]


# ---------------------------------------------------------------------------
# Frames, with a protobuf wire reader written from frame.proto

U64, U32, BOOL, STR, BYTES = "u64", "u32", "bool", "str", "bytes"
OPTIONAL_U64 = "optional u64"  # written even when it is 0
GAP = {1: ("first", U64), 2: ("last", U64)}
ACK = {1: ("epoch", U64), 2: ("acked_seq", U64), 3: ("gaps", [GAP]), 4: ("max_seq", U64)}
SUMMARY = {1: ("epoch", U64), 2: ("sent_max_seq", U64), 3: ("received", ACK)}
POLICY = {1: ("never_server", BOOL), 2: ("hide_ip", BOOL), 3: ("clock", U64)}
# The names of an enum by their numbers; the first one is the default.
KIND = ("MSG_KIND_UNSPECIFIED", "MSG_KIND_TEXT", "MSG_KIND_IMAGE", "MSG_KIND_AUDIO", "MSG_KIND_FILE", "MSG_KIND_VIDEO")
PART = ("FILE_PART_UNSPECIFIED", "FILE_PART_WHOLE", "FILE_PART_SMALL")
FRAME = {
    1: ("hello", {1: ("protocol_version", U32), 2: ("session_id", STR), 3: ("epoch", U64), 4: ("policy", POLICY),
                  5: ("relay_file_limit", OPTIONAL_U64), 6: ("summary", SUMMARY)}),
    2: ("msg", {1: ("message_id", STR), 2: ("seq", U64), 3: ("epoch", U64), 4: ("clock", U64), 5: ("kind", KIND),
                6: ("body", BYTES), 7: ("reply_to", STR)}),
    3: ("ack", ACK),
    4: ("summary", SUMMARY),
    5: ("recall", {1: ("message_id", STR), 2: ("seq", U64), 3: ("epoch", U64), 4: ("clock", U64),
                   5: ("message_seq", U64)}),
    6: ("policy", POLICY),
    7: ("file_get", {1: ("message_id", STR), 2: ("part", PART), 3: ("offset", U64)}),
    8: ("file_chunk", {1: ("message_id", STR), 2: ("part", PART), 3: ("offset", U64), 4: ("data", BYTES)}),
    9: ("file_stop", {1: ("message_id", STR), 2: ("part", PART), 3: ("gone", BOOL)}),
    10: ("files_taken", {1: ("frames", U64)}),
    11: ("ping", {1: ("nonce", U64)}),
    12: ("pong", {1: ("nonce", U64)}),
    13: ("bye", {1: ("reason", STR)}),
}


class Malformed(Exception):
    pass


def _varint(data: bytes, pos: int) -> tuple[int, int]:
    value = shift = 0
    while True:
        if pos >= len(data) or shift > 63:
            raise Malformed
        byte = data[pos]
        pos += 1
        value |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return value, pos


def _fields(data: bytes) -> list[tuple[int, int, Any]]:
    out, pos = [], 0
    while pos < len(data):
        key, pos = _varint(data, pos)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, pos = _varint(data, pos)
        elif wire == 2:
            length, pos = _varint(data, pos)
            if pos + length > len(data):
                raise Malformed
            value, pos = data[pos : pos + length], pos + length
        elif wire in (1, 5):
            size = 8 if wire == 1 else 4
            if pos + size > len(data):
                raise Malformed
            value, pos = data[pos : pos + size], pos + size
        else:
            raise Malformed
        out.append((number, wire, value))
    return out


def _message(data: bytes, schema: dict[int, tuple[str, Any]]) -> dict[str, Any]:
    out: dict[str, Any] = {}
    for number, wire, value in _fields(data):
        if number not in schema:
            continue  # unknown fields are skipped
        name, kind = schema[number]
        if isinstance(kind, list):
            out.setdefault(name, []).append(_message(value, kind[0]))
        elif isinstance(kind, dict):
            out[name] = _message(value, kind)
        elif kind in (U64, OPTIONAL_U64, U32):
            out[name] = value if kind == U32 else str(value)
        elif kind == BOOL:
            out[name] = bool(value)
        elif isinstance(kind, tuple):
            out[name] = kind[value]
        elif kind == STR:
            out[name] = value.decode("utf-8")
        else:
            out[name] = base64.b64encode(value).decode()
    # proto3 leaves default values out, unless the field is optional; so does the JSON mapping.
    optional = {name for name, kind in schema.values() if kind == OPTIONAL_U64}
    return {k: v for k, v in out.items() if k in optional or v not in (0, "0", False, "", KIND[0], PART[0])}


def _frame(data: bytes) -> dict[str, Any] | None:
    body = None
    for number, _, value in _fields(data):
        if number in FRAME:
            name, schema = FRAME[number]
            body = {name: _message(value, schema)}  # the last body wins, as in protobuf
    return body


FRAMES = _load("p2p/frames.json")


def test_every_body_has_a_frame() -> None:
    bodies = {next(iter(case["frame"])) for case in FRAMES["frames"]}
    assert bodies == {name for name, _ in FRAME.values()}


@pytest.mark.parametrize("case", FRAMES["frames"], ids=lambda c: c["id"])
def test_frames(case: dict[str, Any]) -> None:
    data = bytes.fromhex(case["bytes_hex"])
    assert _frame(data) == case["frame"]
    # Fields in field-number order, each once.
    numbers = [n for n, _, _ in _fields(data)]
    assert len(numbers) == 1
    inner = _fields(_fields(data)[0][2])
    assert [n for n, _, _ in inner] == sorted(n for n, _, _ in inner)


@pytest.mark.parametrize("case", FRAMES["decode"], ids=lambda c: c["id"])
def test_decode(case: dict[str, Any]) -> None:
    data = bytes.fromhex(case["bytes_hex"])
    result = case.get("result")
    if result == "malformed":
        with pytest.raises(Malformed):
            _frame(data)
    elif result == "no-body":
        assert _frame(data) is None
    else:
        assert result is None
        assert _frame(data) == case["frame"]


def test_numbers_stay_within_json_integers() -> None:
    limit = 2**53 - 1
    for case in FRAMES["frames"]:
        body = next(iter(case["frame"].values()))
        for name in ("epoch", "seq", "clock", "message_seq", "acked_seq", "max_seq", "sent_max_seq"):
            if name in body:
                assert int(body[name]) <= limit, case["id"]


def test_prologue_fields_are_length_prefixed() -> None:
    # A tiny local binding worked out by hand.
    b = {"kind": "local", "user_id": "@u:x", "device_id": "D", "public_key_hex": "00" * 32,
         "addresses": ["10.0.0.1:1"], "key_hex": "00" * 32}
    expected = b"usir.p2p\x00\x00\x00\x01" + b"\x00\x05local" + b"\x00\x04@u:x" + b"\x00\x01D"
    expected += b"\x00\x20" + bytes(32) + b"\x00\x07" + bytes([4, 10, 0, 0, 1, 0, 1])
    assert _prologue(b) == expected
    assert struct.calcsize(">H") == 2
