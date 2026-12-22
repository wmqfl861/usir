# SPDX-License-Identifier: AGPL-3.0-only
"""Megolm for report evidence, against messages of vodozemac and the shared samples.

fixtures/megolm.json comes from fixtures/make_megolm_fixtures.py: messages vodozemac
made and the key of each. contracts/testvectors/report/megolm-evidence.json is what the
app's core library is tested with as well: the keys the app hands over, and what the
server says of an event with them.
"""

from __future__ import annotations

import base64
import json
import pathlib
from typing import Any

import pytest

from usir_synapse.governance import megolm
from usir_synapse.governance.megolm import (
    MegolmError,
    MessageKey,
    Status,
    check_event,
    parse_message,
    parse_plaintext,
    session_public_key,
)

FIXTURES = json.loads(
    (pathlib.Path(__file__).parent / "fixtures" / "megolm.json").read_text(encoding="utf-8")
)
A = FIXTURES["sessions"]["a"]
B = FIXTURES["sessions"]["b"]
ROOM = A["room_id"]
REPORTED = "@reported:hs1.usir.test"
REPORTER = "@reporter:hs1.usir.test"

SAMPLES = json.loads(
    (
        pathlib.Path(__file__).resolve().parents[4]
        / "contracts/testvectors/report/megolm-evidence.json"
    ).read_text(encoding="utf-8")
)
assert SAMPLES["format"] == "usir-testvectors-v1"


def cited(session: dict, index: int) -> dict:
    return next(m for m in session["messages"] if m["index"] == index)


def key(session: dict, index: int) -> MessageKey:
    return MessageKey.from_b64url(cited(session, index)["message_key"])


def raw(session: dict, index: int) -> bytes:
    return base64.b64decode(cited(session, index)["ciphertext"] + "==")


def opened(session: dict, index: int, message: bytes | None = None) -> bytes:
    """The message decrypted with its own key."""
    data = raw(session, index) if message is None else message
    signer = session_public_key(session["session_id"])
    return key(session, index).decrypt(parse_message(data), signer)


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


# ---- The shared samples ----------------------------------------------------------------


@pytest.mark.parametrize("m", SAMPLES["messages"], ids=lambda m: m["id"])
def test_the_samples_keys_open_their_message(m: dict) -> None:
    signer = session_public_key(SAMPLES["session"]["session_id"])
    message = parse_message(base64.b64decode(m["ciphertext"] + "=" * (-len(m["ciphertext"]) % 4)))
    assert message.index == m["index"]
    sample = MessageKey.from_b64url(m["message_key"])
    assert sample.to_b64url() == m["message_key"]
    assert sample.decrypt(message, signer) == m["plaintext"].encode()


@pytest.mark.parametrize("c", SAMPLES["checks"], ids=lambda c: c["id"])
def test_what_the_samples_say_of_each_event(c: dict) -> None:
    checked = check_event(
        MessageKey.from_b64url(c["message_key"]),
        c["event"],
        room_id=SAMPLES["session"]["room_id"],
        reporter=REPORTER,
    )
    result = c["result"]
    assert (checked.status.value, checked.reason) == (result["status"], result.get("failure"))
    if checked.status is Status.VERIFIED:
        assert checked.event == {"type": result["event_type"], "content": result["content"]}
    else:
        assert checked.event is None


@pytest.mark.parametrize("refused", SAMPLES["refused_keys"], ids=lambda r: r["id"])
def test_the_samples_that_are_no_keys(refused: dict) -> None:
    with pytest.raises(MegolmError, match="key_format"):
        MessageKey.from_b64url(refused["message_key"])


# ---- The key ---------------------------------------------------------------------------


@pytest.mark.parametrize("value", [None, 5, b"A" * 43, ["A" * 43], "ä" * 43])
def test_a_key_is_text(value: object) -> None:
    with pytest.raises(MegolmError, match="key_format"):
        MessageKey.from_b64url(value)


@pytest.mark.parametrize("length", [0, 31, 33, 80])
def test_a_key_has_32_bytes(length: int) -> None:
    with pytest.raises(MegolmError, match="key_size"):
        MessageKey(bytes(length))


def test_a_key_is_never_shown() -> None:
    secret = key(A, 1)
    shown = repr(secret) + str(secret) + f"{[secret]}"
    assert shown.count("MessageKey()") == 3
    assert secret.to_b64url() not in shown


# ---- Decrypting ----------------------------------------------------------------------


def test_every_message_opens_with_its_own_key() -> None:
    for session in (A, B):
        for m in session["messages"]:
            assert parse_message(raw(session, m["index"])).index == m["index"]
            assert opened(session, m["index"]) == m["plaintext"].encode()


def test_a_key_opens_neither_earlier_nor_later_messages_of_its_session() -> None:
    signer = session_public_key(A["session_id"])
    indices = [m["index"] for m in A["messages"]]
    refused = 0
    for own in indices:
        for other in indices:
            if own == other:
                continue
            with pytest.raises(MegolmError, match="bad_mac"):
                key(A, own).decrypt(parse_message(raw(A, other)), signer)
            refused += 1
    assert refused == len(indices) * (len(indices) - 1) == 132


def test_a_changed_byte_anywhere_fails_the_signature() -> None:
    data = raw(A, 2)
    for pos in (0, 1, 2, 5, len(data) // 2, len(data) - 72, len(data) - 65, len(data) - 1):
        changed = bytearray(data)
        changed[pos] ^= 0x01
        with pytest.raises(MegolmError) as caught:
            opened(A, 2, bytes(changed))
        assert caught.value.reason in {
            "bad_signature",
            "message_version",
            "message_truncated",
            "message_malformed",
        }, pos


def test_a_message_of_another_session_fails_the_signature() -> None:
    with pytest.raises(MegolmError, match="bad_signature"):
        key(B, 0).decrypt(parse_message(raw(B, 0)), session_public_key(A["session_id"]))


# ---- Parsing -------------------------------------------------------------------------


BLOCK = bytes(16)


def frame(fields: bytes) -> bytes:
    return bytes((3,)) + fields + bytes(8) + bytes(64)


@pytest.mark.parametrize(
    ("data", "reason"),
    [
        (b"", "message_size"),
        (bytes(73), "message_size"),
        (frame(b"\x08\x00\x12\x10" + BLOCK)[:-80], "message_size"),
        (bytes(1) * 65537, "message_size"),
        (b"\x02" + frame(b"\x08\x00\x12\x10" + BLOCK)[1:], "message_version"),
        (b"\x04" + frame(b"\x08\x00\x12\x10" + BLOCK)[1:], "message_version"),
        (frame(b"\x08\x05"), "message_malformed"),  # no ciphertext
        (frame(b"\x08\x05\x12\x00"), "message_malformed"),  # an empty one
        (frame(b"\x08" + b"\xff" * 9 + b"\x02\x12\x10" + BLOCK), "message_malformed"),  # 65 bits
        (frame(b"\x08" + b"\x80" * 10 + b"\x00\x12\x10" + BLOCK), "message_malformed"),  # 11 bytes
        (frame(b"\x08\x00\x12\x11" + BLOCK), "message_truncated"),  # length past the end
        (frame(b"\x12\x10" + BLOCK + b"\x08"), "message_truncated"),  # no index after its tag
        (frame(b"\x12\x10" + BLOCK + b"\x08\x80"), "message_truncated"),  # nor all of it
        (frame(b"\x12\x10" + BLOCK + b"\x19\x00"), "message_truncated"),  # 64 bits cut short
        (frame(b"\x12\x10" + BLOCK + b"\x1d\x00"), "message_truncated"),  # 32 bits cut short
        (frame(b"\x12\x10" + BLOCK + b"\x1b"), "message_truncated"),  # a group without its end
        (frame(b"\x12\x10" + BLOCK + b"\x1b\x24"), "message_malformed"),  # the end of another
        (frame(b"\x12\x10" + BLOCK + b"\x1c"), "message_malformed"),  # an end without its group
        (frame(b"\x12\x10" + BLOCK + b"\x1e"), "message_malformed"),  # there is no type 6
    ],
    ids=lambda value: value if isinstance(value, str) else value[:24].hex(),
)
def test_malformed_messages(data: bytes, reason: str) -> None:
    with pytest.raises(MegolmError) as caught:
        parse_message(data)
    assert caught.value.reason == reason


def test_largest_index_parses() -> None:
    message = parse_message(frame(b"\x08\xff\xff\xff\xff\x0f\x12\x10" + BLOCK))
    assert message.index == megolm.MAX_INDEX
    assert len(message.ciphertext) == 16


#: Ways to write the two fields of a message, index 2 here, that vodozemac 0.10.0 opens
#: (tried with its Python bindings): it reads them as protobuf and checks the MAC and
#: the signature over the usual way. The third argument is the ciphertext alone.
WRITTEN = {
    "as usual": lambda index, field, _: index + field,
    "in reverse order": lambda index, field, _: field + index,
    "with another field after": lambda index, field, _: index + field + b"\x1a\x03abc",
    "with another field before": lambda index, field, _: b"\x1a\x03abc" + index + field,
    "with 64 bits": lambda index, field, _: b"\x19" + bytes(8) + index + field,
    "with 32 bits": lambda index, field, _: b"\x1d" + bytes(4) + index + field,
    "with a varint": lambda index, field, _: b"\x18\xff\x01" + index + field,
    "with groups": lambda index, field, _: b"\x1b\x23\x08\x07\x24\x1c" + index + field,
    "with another index before": lambda index, field, _: b"\x08\x07" + index + field,
    "with another ciphertext before": lambda index, field, _: b"\x12\x10" + BLOCK + index + field,
    "index in more bytes": lambda index, field, _: b"\x08\x82\x80\x00" + field,
    "index in ten bytes": lambda index, field, _: b"\x08\x82" + b"\x80" * 8 + b"\x00" + field,
    "index past 32 bits": lambda index, field, _: b"\x08\x82\x80\x80\x80\x10" + field,
    "length in more bytes": lambda index, field, c: (
        index + b"\x12" + bytes((len(c) & 0x7F | 0x80, len(c) >> 7 | 0x80, 0)) + c
    ),
}


@pytest.mark.parametrize("name", WRITTEN)
def test_a_message_opens_however_its_fields_are_written(name: str) -> None:
    data = raw(A, 2)
    usual = data[:-72]
    ciphertext = parse_message(data).ciphertext
    index, field = usual[1:3], usual[3:]
    assert index == b"\x08\x02" and field.endswith(ciphertext)
    written = data[:1] + WRITTEN[name](index, field, ciphertext) + data[-72:]
    assert (written == data) == (name == "as usual")
    message = parse_message(written)
    assert (message.index, message.ciphertext) == (2, ciphertext)
    assert message.authenticated == usual
    assert opened(A, 2, written) == cited(A, 2)["plaintext"].encode()
    checked = check_event(
        key(A, 2), event(A, 2, ciphertext=unpadded(written)), room_id=ROOM, reporter=REPORTER
    )
    assert checked.status is Status.VERIFIED


def test_what_a_message_without_an_index_has() -> None:
    # Index 0, which vodozemac writes and does not need to read it.
    message = parse_message(frame(b"\x12\x10" + BLOCK))
    assert (message.index, message.authenticated) == (0, b"\x03\x08\x00\x12\x10" + BLOCK)


@pytest.mark.parametrize(
    "session_id",
    [
        None,
        7,
        "",
        "not base64!",
        "ä" * 43,
        unpadded(bytes(31)),
        unpadded(bytes(33)),
        unpadded(b"\xfb" * 32).replace("+", "-"),  # base64url, not base64
    ],
)
def test_session_ids_that_are_no_key(session_id: object) -> None:
    with pytest.raises(MegolmError, match="bad_session_id"):
        session_public_key(session_id)


# ---- The checks of the contract --------------------------------------------------------


def test_a_cited_event_is_verified_and_decrypted() -> None:
    checked = check_event(key(A, 1), event(A, 1), room_id=ROOM, reporter=REPORTER)
    assert checked.status is Status.VERIFIED
    assert checked.reason is None
    assert checked.event == {
        "type": "m.room.message",
        "content": {"msgtype": "m.text", "body": "测试消息 1"},
    }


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
            "bad_signature",
        ),
        (
            "no session",
            lambda: _without(event(A, 1), "content") | {"content": {"algorithm": megolm.ALGORITHM}},
            Status.FAILED,
            "bad_session_id",
        ),
        (
            "copied ciphertext",
            lambda: event(A, 1, ciphertext=cited(B, 0)["ciphertext"]),
            Status.FAILED,
            "bad_signature",
        ),
        ("bad base64", lambda: event(A, 1, ciphertext="***"), Status.FAILED, "not_base64"),
        ("ciphertext not text", lambda: event(A, 1, ciphertext=5), Status.FAILED, "not_base64"),
        ("another message", lambda: event(A, 0), Status.FAILED, "bad_mac"),
    ],
)
def test_checks_that_fail(name: str, make: Any, status: Status, reason: str) -> None:
    checked = check_event(key(A, 1), make(), room_id=ROOM, reporter=REPORTER)
    assert (checked.status, checked.reason) == (status, reason), name
    assert checked.event is None


@pytest.mark.parametrize(
    ("index", "reason"),
    [(6, "other_room"), (7, "plaintext_not_json")],
)
def test_plaintexts_that_are_no_event_of_the_room(index: int, reason: str) -> None:
    checked = check_event(key(A, index), event(A, index), room_id=ROOM, reporter=REPORTER)
    assert (checked.status, checked.reason) == (Status.FAILED, reason)
    assert checked.event is None


def _reveal(monkeypatch: pytest.MonkeyPatch, plaintext: bytes, **content: Any) -> megolm.Checked:
    """The checks of an event with this plaintext and outer content."""
    monkeypatch.setattr(MessageKey, "decrypt", lambda self, message, signer: plaintext)
    return check_event(key(A, 1), event(A, 1, **content), room_id=ROOM, reporter=REPORTER)


def test_a_plaintext_nested_too_deeply_is_no_json(monkeypatch: pytest.MonkeyPatch) -> None:
    # Python's json gives up on deep nesting with RecursionError, not ValueError; the
    # sender of a message chooses its plaintext, so this must not fail the report.
    checked = _reveal(monkeypatch, b"[" * 100_000 + b"]" * 100_000)
    assert (checked.status, checked.reason) == (Status.FAILED, "plaintext_not_json")
    assert checked.event is None


@pytest.mark.parametrize(
    ("plaintext", "value"),
    [
        (b'{"body": "a\xffb"}', {"body": "a\ufffdb"}),
        (b'{"body": "a\xc3(b"}', {"body": "a\ufffd(b"}),
        (b'{"body": "a\xe6\xb6"}', {"body": "a\ufffd"}),  # one for a sequence cut short
        (b'{"body": "a\xed\xa0\x80"}', {"body": "a" + "\ufffd" * 3}),  # half of a pair as bytes
        (b'{"bo\xffdy": "a"}', {"bo\ufffddy": "a"}),
        (b'{"u": "\\ud83d\\ude00"}', {"u": "\U0001f600"}),
        (b'{"u": 9999999999999999999}', {"u": 9999999999999999999}),
        (b'{"u": ' + b"1" * 308 + b"}", {"u": float("1" * 308)}),
        (b'{"u": 1, "u": 2}', {"u": 2}),
    ],
)
def test_plaintexts_read_as_the_app_reads_them(plaintext: bytes, value: object) -> None:
    # The values serde_json 1.0.157 gives after String::from_utf8_lossy.
    assert parse_plaintext(plaintext) == value


@pytest.mark.parametrize(
    "plaintext",
    [
        b"",
        b'{"body": \xff"a"}',
        b'{"u": NaN}',
        b'{"u": -Infinity}',
        b'{"u": 1e999}',
        b'{"u": -1e999}',
        b'{"u": ' + b"1" * 310 + b"}",
        b'{"u": ' + b"1" * 5000 + b"}",
        b'{"u": "\\ud800"}',
        b'{"\\udc00": 1}',
        b'{"u": "\x01"}',
        b'\xef\xbb\xbf{"u": 1}',
        b'{"u": 1}x',
    ],
)
def test_plaintexts_the_app_cannot_read_either(plaintext: bytes) -> None:
    with pytest.raises(MegolmError, match="plaintext_not_json"):
        parse_plaintext(plaintext)


RELATION = {"rel_type": "m.replace", "event_id": "$event0"}


@pytest.mark.parametrize(
    ("inner", "outer", "shown"),
    [
        ({"body": "* b"}, RELATION, {"body": "* b", "m.relates_to": RELATION}),
        ({"body": "b"}, None, {"body": "b"}),
        # What is encrypted counts, as in the clients.
        ({"m.relates_to": {"x": 1}}, RELATION, {"m.relates_to": {"x": 1}}),
        ("no object", RELATION, "no object"),
    ],
)
def test_the_relation_of_the_stored_event_is_shown(
    monkeypatch: pytest.MonkeyPatch, inner: Any, outer: Any, shown: Any
) -> None:
    plaintext = json.dumps({"type": "m.room.message", "content": inner, "room_id": ROOM}).encode()
    outer_content = {} if outer is None else {"m.relates_to": outer}
    checked = _reveal(monkeypatch, plaintext, **outer_content)
    assert checked.status is Status.VERIFIED
    assert checked.event == {"type": "m.room.message", "content": shown}


REASONS = {
    "not_base64",
    "message_truncated",
    "message_malformed",
    "message_size",
    "message_version",
    "key_format",
    "key_size",
    "bad_session_id",
    "bad_signature",
    "bad_mac",
    "bad_ciphertext",
    "bad_padding",
    "plaintext_not_json",
}


def test_errors_carry_fixed_words_only() -> None:
    secret = cited(A, 0)["message_key"]
    for attempt in (
        lambda: MessageKey.from_b64url(secret[:-4]),
        lambda: MessageKey(b"\x01" * 31),
        lambda: session_public_key(A["session_id"][:-4]),
        lambda: parse_message(raw(A, 1)[:80]),
        lambda: opened(A, 0, raw(A, 1)),
        lambda: parse_plaintext(b"no JSON"),
    ):
        with pytest.raises(MegolmError) as caught:
            attempt()
        assert caught.value.reason in REASONS
        assert str(caught.value) == caught.value.reason
