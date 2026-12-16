# SPDX-License-Identifier: AGPL-3.0-only
"""Generates megolm.json: Megolm sessions, messages and key exports made by vodozemac.

The governance sub-package checks report evidence with its own Megolm code, written
from the Megolm specification (spec.matrix.org, "Megolm group ratchet"). These
fixtures pin it to an independent implementation, vodozemac, which the apps use
through the Matrix Rust SDK. vodozemac is Apache-2.0 and its Python bindings MIT;
they are needed only to run this script, never by the module or its tests:

    python3 -m venv /tmp/vodozemac
    /tmp/vodozemac/bin/pip install vodozemac==0.10.0
    /tmp/vodozemac/bin/python \
        server/synapse-modules/tests/governance/fixtures/make_megolm_fixtures.py

Keys are random, so every run changes every value; the tests read whatever the file
holds. All names and texts are made up.
"""

import json
import pathlib

import vodozemac

OUT = pathlib.Path(__file__).with_name("megolm.json")
ROOM = "!" + "t" * 43
OTHER_ROOM = "!" + "u" * 43

# Indices on both sides of every boundary of the four ratchet parts, and some others.
RATCHET_INDICES = [
    1,
    2,
    3,
    254,
    255,
    256,
    257,
    511,
    512,
    4660,
    65535,
    65536,
    65537,
    65792,
    16777215,
    16777216,
    16777217,
    16843009,
    0x01020304,
    0x7FFFFFFF,
    0xFFFFFF00,
    0xFFFFFFFE,
    0xFFFFFFFF,
]


def b64url(text: str) -> str:
    return text.replace("+", "-").replace("/", "_").rstrip("=")


def export(session: vodozemac.InboundGroupSession, index: int) -> str:
    return b64url(session.export_at(index).to_base64())


def plaintext(index: int, room_id: str = ROOM) -> str:
    event = {
        "type": "m.room.message",
        "content": {"msgtype": "m.text", "body": f"测试消息 {index}"},
        "room_id": room_id,
    }
    return json.dumps(event, ensure_ascii=False, separators=(",", ":"))


def ratchet_fixture() -> dict:
    outbound = vodozemac.GroupSession()
    inbound = vodozemac.InboundGroupSession(outbound.session_key)
    return {
        "session_id": outbound.session_id,
        "exports": {"0": export(inbound, 0)}
        | {str(index): export(inbound, index) for index in RATCHET_INDICES},
    }


def session_a() -> dict:
    outbound = vodozemac.GroupSession()
    inbound = vodozemac.InboundGroupSession(outbound.session_key)
    texts = {index: plaintext(index) for index in (0, 1, 2, 3, 4, 5, 255, 256, 257, 65539)}
    texts[6] = plaintext(6, OTHER_ROOM)
    texts[7] = "not json"
    messages = []
    for index in range(max(texts) + 1):
        text = texts.get(index, plaintext(index))
        message = outbound.encrypt(text.encode())
        assert message.message_index() == index
        if index in texts:
            messages.append({"index": index, "ciphertext": message.to_base64(), "plaintext": text})
    return {
        "session_id": outbound.session_id,
        "room_id": ROOM,
        "other_room_id": OTHER_ROOM,
        "exports": {str(index): export(inbound, index) for index in (0, 3, 250, 256)},
        "messages": messages,
    }


def session_b() -> dict:
    outbound = vodozemac.GroupSession()
    inbound = vodozemac.InboundGroupSession(outbound.session_key)
    message = outbound.encrypt(plaintext(0).encode())
    return {
        "session_id": outbound.session_id,
        "room_id": ROOM,
        "exports": {"0": export(inbound, 0)},
        "messages": [{"index": 0, "ciphertext": message.to_base64(), "plaintext": plaintext(0)}],
    }


def main() -> None:
    fixtures = {
        "generator": "vodozemac 0.10.0 (Python bindings)",
        "ratchet": ratchet_fixture(),
        "sessions": {"a": session_a(), "b": session_b()},
    }
    # Every export decrypts with vodozemac itself, so the file holds no broken keys.
    for session in fixtures["sessions"].values():
        for start, key in session["exports"].items():
            inbound = vodozemac.InboundGroupSession.import_session(
                vodozemac.ExportedSessionKey(key.replace("-", "+").replace("_", "/"))
            )
            assert inbound.first_known_index == int(start)
            for message in session["messages"]:
                if message["index"] >= int(start):
                    encrypted = vodozemac.MegolmMessage.from_base64(message["ciphertext"])
                    decrypted = inbound.decrypt(encrypted)
                    assert decrypted.plaintext.decode() == message["plaintext"]
    OUT.write_text(json.dumps(fixtures, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
