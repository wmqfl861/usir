# SPDX-License-Identifier: AGPL-3.0-only
"""Megolm for report evidence, checked against sessions and messages made by vodozemac.

fixtures/megolm.json comes from fixtures/make_megolm_fixtures.py. The ratchet is
also checked step by step against the definition in the Megolm specification.
"""

from __future__ import annotations

import base64
import hmac
import itertools
import json
import pathlib
from typing import Any

import pytest

from usir_synapse.governance import megolm
from usir_synapse.governance.megolm import (
    ExportedSession,
    MegolmError,
    Status,
    advance,
    check_event,
    parse_message,
)

FIXTURES = json.loads(
    (pathlib.Path(__file__).parent / "fixtures" / "megolm.json").read_text(encoding="utf-8")
)
RATCHET = FIXTURES["ratchet"]
A = FIXTURES["sessions"]["a"]
B = FIXTURES["sessions"]["b"]
ROOM = A["room_id"]
REPORTED = "@reported:hs1.usir.test"
REPORTER = "@reporter:hs1.usir.test"

REASONS = {
    "not_base64",
    "index_out_of_range",
    "message_truncated",
    "message_malformed",
    "message_size",
    "message_version",
    "key_size",
    "key_version",
    "key_invalid",
    "before_export",
    "bad_signature",
    "bad_mac",
    "bad_ciphertext",
    "bad_padding",
}


def key(session: dict, start: int) -> ExportedSession:
    return ExportedSession.from_b64url(session["exports"][str(start)])


def cited(session: dict, index: int) -> dict:
    return next(m for m in session["messages"] if m["index"] == index)


def raw(session: dict, index: int) -> bytes:
    return base64.b64decode(cited(session, index)["ciphertext"] + "==")


def event(session: dict, index: int, **content: Any) -> dict:
    return {
        "type": "m.room.encrypted",
        "room_id": session["room_id"],
        "sender": REPORTED,
        "event_id": f"$event{index}",
        "content": {
            "algorithm": megolm.ALGORITHM,
            "ciphertext": cited(session, index)["ciphertext"],
            "session_id": session["session_id"],
            "device_id": "REPORTEDDEVICE",
        }
        | content,
    }


def unpadded(data: bytes) -> str:
    return base64.b64encode(data).decode().rstrip("=")


# ---- The ratchet ---------------------------------------------------------------------


def _h(part: bytes, which: int) -> bytes:
    return hmac.digest(part, bytes((which,)), "sha256")


def step(r: megolm.Ratchet, i: int) -> megolm.Ratchet:
    """R_i from R_(i-1), exactly as the specification defines it."""
    r0, r1, r2, r3 = r
    if i % 2**24 == 0:
        return _h(r0, 0), _h(r0, 1), _h(r0, 2), _h(r0, 3)
    if i % 2**16 == 0:
        return r0, _h(r1, 1), _h(r1, 2), _h(r1, 3)
    if i % 2**8 == 0:
        return r0, r1, _h(r2, 2), _h(r2, 3)
    return r0, r1, r2, _h(r3, 3)


def test_ratchet_matches_vodozemac_on_both_sides_of_every_boundary() -> None:
    exports = {int(i): ExportedSession.from_b64url(k) for i, k in RATCHET["exports"].items()}
    start = exports[0]
    assert start.session_id == RATCHET["session_id"]
    for index, exported in exports.items():
        assert exported.index == index
        assert exported.public_key == start.public_key
        assert advance(start.ratchet, 0, index) == exported.ratchet, index
    for low, high in itertools.pairwise(sorted(exports)):
        assert advance(exports[low].ratchet, low, high) == exports[high].ratchet, (low, high)


def test_ratchet_jumps_equal_single_steps() -> None:
    r = ExportedSession.from_b64url(RATCHET["exports"]["0"]).ratchet
    start = r
    checkpoints = {1, 2, 255, 256, 257, 511, 512, 4660, 65535, 65536, 65537, 65792, 70000}
    at_250 = start
    for i in range(1, 70001):
        r = step(r, i)
        if i == 250:
            at_250 = r
        if i in checkpoints:
            assert advance(start, 0, i) == r, i
            if i >= 250:
                assert advance(at_250, 250, i) == r, i
    assert advance(r, 70000, 70000) == r


def test_ratchet_needs_at_most_1026_hashes(monkeypatch: pytest.MonkeyPatch) -> None:
    """The longest move, from 0 to 2^32 - 1: 255 steps of each part, and the
    re-seeding of the parts below each of the top three (3 + 2 + 1)."""
    calls = 0
    real = megolm._hash

    def counted(part: bytes, which: int) -> bytes:
        nonlocal calls
        calls += 1
        return real(part, which)

    monkeypatch.setattr(megolm, "_hash", counted)
    start = ExportedSession.from_b64url(RATCHET["exports"]["0"])
    assert advance(start.ratchet, 0, megolm.MAX_INDEX) == key(RATCHET, megolm.MAX_INDEX).ratchet
    assert calls == 4 * 255 + 3 + 2 + 1


@pytest.mark.parametrize(("index", "target"), [(5, 4), (-1, 3), (0, 2**32)])
def test_ratchet_only_moves_forward_within_32_bits(index: int, target: int) -> None:
    start = key(RATCHET, 0)
    with pytest.raises(MegolmError, match="index_out_of_range"):
        advance(start.ratchet, index, target)


# ---- Decrypting ----------------------------------------------------------------------


def test_every_export_opens_its_message_and_all_later_ones() -> None:
    opened = 0
    for start in (0, 3, 250, 256):
        exported = key(A, start)
        assert exported.session_id == A["session_id"]
        for m in A["messages"]:
            message = parse_message(raw(A, m["index"]))
            assert message.index == m["index"]
            if m["index"] >= start:
                assert exported.decrypt(message) == m["plaintext"].encode()
                opened += 1
            else:
                with pytest.raises(MegolmError, match="before_export"):
                    exported.decrypt(message)
    assert opened == 12 + 9 + 4 + 3


def test_a_wrong_ratchet_fails_the_mac() -> None:
    exported = key(A, 0)
    parts = list(exported.ratchet)
    parts[3] = bytes(32)
    wrong = ExportedSession(
        exported.index, (parts[0], parts[1], parts[2], parts[3]), exported.public_key
    )
    with pytest.raises(MegolmError, match="bad_mac"):
        wrong.decrypt(parse_message(raw(A, 1)))


def test_a_changed_byte_anywhere_fails_the_signature() -> None:
    data = raw(A, 2)
    exported = key(A, 0)
    for pos in (0, 1, 2, 5, len(data) // 2, len(data) - 72, len(data) - 65, len(data) - 1):
        changed = bytearray(data)
        changed[pos] ^= 0x01
        with pytest.raises(MegolmError) as caught:
            exported.decrypt(parse_message(bytes(changed)))
        assert caught.value.reason in {
            "bad_signature",
            "message_version",
            "message_malformed",
        }, pos


def test_a_message_of_another_session_fails_the_signature() -> None:
    with pytest.raises(MegolmError, match="bad_signature"):
        key(A, 0).decrypt(parse_message(raw(B, 0)))


# ---- Parsing -------------------------------------------------------------------------


def frame(fields: bytes, ciphertext_blocks: int = 1) -> bytes:
    return bytes((3,)) + fields + bytes(16 * ciphertext_blocks) + bytes(8) + bytes(64)


@pytest.mark.parametrize(
    ("data", "reason"),
    [
        (b"", "message_size"),
        (bytes(73), "message_size"),
        (frame(b"\x08\x00\x12\x10")[:-80], "message_size"),
        (b"\x02" + frame(b"\x08\x00\x12\x10")[1:], "message_version"),
        (frame(b"\x12\x10\x08\x00"), "message_malformed"),  # fields out of order
        (frame(b"\x08\x80\x00\x12\x10"), "message_malformed"),  # redundant varint byte
        (frame(b"\x08\xff\xff\xff\xff\x7f\x12\x10"), "message_malformed"),  # over 32 bits
        (frame(b"\x08\xff\xff\xff\xff\xff\x01\x12\x10"), "message_malformed"),  # six bytes
        (frame(b"\x08\x00\x12\x11"), "message_malformed"),  # length past the end
        (frame(b"\x08\x00\x12\x0f"), "message_malformed"),  # length short of the end
        (frame(b"\x08\x00\x1a\x10"), "message_malformed"),  # unknown field
        (bytes(1) * 65537, "message_size"),
    ],
)
def test_malformed_messages(data: bytes, reason: str) -> None:
    with pytest.raises(MegolmError) as caught:
        parse_message(data)
    assert caught.value.reason == reason


def test_largest_index_parses() -> None:
    message = parse_message(frame(b"\x08\xff\xff\xff\xff\x0f\x12\x10"))
    assert message.index == megolm.MAX_INDEX
    assert len(message.ciphertext) == 16


@pytest.mark.parametrize(
    ("text", "reason"),
    [
        ("", "key_size"),
        (base64.urlsafe_b64encode(bytes(164)).decode(), "key_size"),
        (base64.urlsafe_b64encode(b"\x02" + bytes(164)).decode(), "key_version"),
        (base64.urlsafe_b64encode(b"\x02" + bytes(228)).decode(), "key_size"),  # sharing format
        ("not base64!", "not_base64"),
        (None, "not_base64"),
        ("ä" * 220, "not_base64"),
    ],
)
def test_malformed_exports(text: object, reason: str) -> None:
    with pytest.raises(MegolmError) as caught:
        ExportedSession.from_b64url(text)
    assert caught.value.reason == reason


def test_exports_must_be_base64url_not_base64() -> None:
    text = A["exports"]["0"]
    data = base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    standard = base64.b64encode(data).decode()
    assert ExportedSession.from_b64url(text) == ExportedSession.from_bytes(data)
    if "+" in standard or "/" in standard:
        with pytest.raises(MegolmError, match="not_base64"):
            ExportedSession.from_b64url(standard)
    # Padding is tolerated.
    assert ExportedSession.from_b64url(base64.urlsafe_b64encode(data).decode()).index == 0


# ---- The checks of the contract --------------------------------------------------------


def test_a_cited_event_is_verified_and_decrypted() -> None:
    checked = check_event(key(A, 0), event(A, 1), room_id=ROOM, reporter=REPORTER)
    assert checked.status is Status.VERIFIED
    assert checked.reason is None
    assert checked.event == {
        "type": "m.room.message",
        "content": {"msgtype": "m.text", "body": "测试消息 1"},
    }


def test_later_events_of_the_session_open_far_beyond_the_export() -> None:
    checked = check_event(key(A, 3), event(A, 65539), room_id=ROOM, reporter=REPORTER)
    assert checked.status is Status.VERIFIED
    assert checked.event is not None
    assert checked.event["content"]["body"] == "测试消息 65539"


def _without(e: dict, field: str) -> dict:
    return {k: v for k, v in e.items() if k != field}


@pytest.mark.parametrize(
    ("name", "make", "status", "reason"),
    [
        ("missing", lambda: None, Status.NOT_FOUND, "no_such_event"),
        (
            "other room",
            lambda: event(A, 1) | {"room_id": A["other_room_id"]},
            Status.NOT_FOUND,
            "no_such_event",
        ),
        ("no room", lambda: _without(event(A, 1), "room_id"), Status.NOT_FOUND, "no_such_event"),
        ("own event", lambda: event(A, 1) | {"sender": REPORTER}, Status.FAILED, "own_event"),
        (
            "plain message",
            lambda: event(A, 1) | {"type": "m.room.message"},
            Status.FAILED,
            "not_encrypted",
        ),
        ("no content", lambda: _without(event(A, 1), "content"), Status.FAILED, "not_encrypted"),
        (
            "olm",
            lambda: event(A, 1, algorithm="m.olm.v1.curve25519-aes-sha2"),
            Status.FAILED,
            "not_megolm",
        ),
        (
            "other session",
            lambda: event(A, 1, session_id=B["session_id"]),
            Status.FAILED,
            "other_session",
        ),
        (
            "no session",
            lambda: _without(event(A, 1), "content") | {"content": {"algorithm": megolm.ALGORITHM}},
            Status.FAILED,
            "other_session",
        ),
        (
            "copied ciphertext",
            lambda: event(A, 1, ciphertext=cited(B, 0)["ciphertext"]),
            Status.FAILED,
            "bad_signature",
        ),
        ("bad base64", lambda: event(A, 1, ciphertext="***"), Status.FAILED, "not_base64"),
        ("ciphertext not text", lambda: event(A, 1, ciphertext=5), Status.FAILED, "not_base64"),
        ("before the export", lambda: event(A, 0), Status.FAILED, "before_export"),
        ("plaintext of another room", lambda: event(A, 6), Status.FAILED, "other_room"),
        ("plaintext not json", lambda: event(A, 7), Status.FAILED, "plaintext_not_json"),
    ],
)
def test_checks_that_fail(name: str, make: Any, status: Status, reason: str) -> None:
    exported = key(A, 3) if name == "before the export" else key(A, 0)
    checked = check_event(exported, make(), room_id=ROOM, reporter=REPORTER)
    assert (checked.status, checked.reason) == (status, reason), name
    assert checked.event is None


def test_a_plaintext_nested_too_deeply_is_no_json(monkeypatch: pytest.MonkeyPatch) -> None:
    # Python's json gives up on deep nesting with RecursionError, not ValueError; the
    # sender of a message chooses its plaintext, so this must not fail the report.
    deep = b"[" * 100_000 + b"]" * 100_000
    monkeypatch.setattr(ExportedSession, "decrypt", lambda self, message: deep)
    checked = check_event(key(A, 0), event(A, 1), room_id=ROOM, reporter=REPORTER)
    assert (checked.status, checked.reason) == (Status.FAILED, "plaintext_not_json")
    assert checked.event is None


def test_a_key_of_another_session_does_not_open_the_event() -> None:
    checked = check_event(key(B, 0), event(A, 1), room_id=ROOM, reporter=REPORTER)
    assert (checked.status, checked.reason) == (Status.FAILED, "other_session")


def test_errors_carry_fixed_words_only() -> None:
    secret = A["exports"]["0"]
    for attempt in (
        lambda: ExportedSession.from_b64url(secret[:-4]),
        lambda: parse_message(raw(A, 1)[:80]),
    ):
        with pytest.raises(MegolmError) as caught:
            attempt()
        assert caught.value.reason in REASONS
        assert str(caught.value) == caught.value.reason
