# SPDX-License-Identifier: AGPL-3.0-only
"""Generates megolm.json: Megolm messages made by vodozemac, and the key of each.

The governance sub-package checks report evidence with its own Megolm code, written
from the Megolm specification (spec.matrix.org, "Megolm group ratchet"). These
fixtures pin it to an independent implementation, vodozemac, which the apps use
through the Matrix Rust SDK. vodozemac is Apache-2.0 and its Python bindings MIT;
they are needed only to run this script, never by the module or its tests:

    python3 -m venv /tmp/vodozemac
    /tmp/vodozemac/bin/pip install vodozemac==0.10.0
    /tmp/vodozemac/bin/python \
        server/synapse-modules/tests/governance/fixtures/make_megolm_fixtures.py

The key of a message is worked out as the reporter's app does it, from the session as
vodozemac exports it at that message (MegolmMessageKey in
contracts/http/client-governance.yaml). The samples the app's tests share are another
file, contracts/testvectors/report/megolm-evidence.json.

Keys are random, so every run changes every value; the tests read whatever the file
holds. All names and texts are made up.
"""

import base64
import hashlib
import hmac
import json
import pathlib

import vodozemac

OUT = pathlib.Path(__file__).with_name("megolm.json")
ROOM = "!" + "t" * 43
OTHER_ROOM = "!" + "u" * 43


def message_key(session: vodozemac.InboundGroupSession, index: int) -> str:
    exported = session.export_at(index).to_base64()
    data = base64.b64decode(exported + "=" * (-len(exported) % 4))
    assert len(data) == 165  # version, index, the 128 bytes of the ratchet, public key
    key = hmac.new(bytes(32), data[5:133], hashlib.sha256).digest()
    return base64.urlsafe_b64encode(key).decode("ascii").rstrip("=")


def plaintext(index: int, room_id: str = ROOM) -> str:
    event = {
        "type": "m.room.message",
        "content": {"msgtype": "m.text", "body": f"测试消息 {index}"},
        "room_id": room_id,
    }
    return json.dumps(event, ensure_ascii=False, separators=(",", ":"))


def session(texts: dict[int, str]) -> dict:
    """A session with a message at each index of ``texts``."""
    outbound = vodozemac.GroupSession()
    inbound = vodozemac.InboundGroupSession(outbound.session_key)
    messages = []
    for index in range(max(texts) + 1):
        text = texts.get(index, plaintext(index))
        message = outbound.encrypt(text.encode())
        assert message.message_index() == index
        if index not in texts:
            continue
        # vodozemac opens it itself, so the file holds no broken messages.
        assert inbound.decrypt(message).plaintext.decode() == text
        messages.append(
            {
                "index": index,
                "message_key": message_key(inbound, index),
                "ciphertext": message.to_base64(),
                "plaintext": text,
            }
        )
    return {"session_id": outbound.session_id, "room_id": ROOM, "messages": messages}


def main() -> None:
    # Indices of one, two and three bytes in the message format.
    texts = {index: plaintext(index) for index in (0, 1, 2, 3, 4, 5, 255, 256, 257, 65539)}
    texts[6] = plaintext(6, OTHER_ROOM)
    texts[7] = "not json"
    fixtures = {
        "generator": "vodozemac 0.10.0 (Python bindings)",
        "sessions": {
            "a": {**session(texts), "other_room_id": OTHER_ROOM},
            "b": session({0: plaintext(0)}),
        },
    }
    OUT.write_text(json.dumps(fixtures, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
