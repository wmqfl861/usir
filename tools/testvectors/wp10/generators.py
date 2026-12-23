# SPDX-License-Identifier: AGPL-3.0-only
"""WP10's test vector files: contracts/testvectors/report/.

generate.py picks up GENERATORS from here. The keys and messages come from
megolm_ref.py; the cases, what the server says of them, and the files that messages name
are listed below. Every key, account and text is a public test value, never to be used
for anything real.
"""

from __future__ import annotations

import base64
import hashlib
import json
from typing import Any

from generate import IDENTITY_POINT, small_order_r_signature, vector_file
from wp10 import megolm_ref as ref

SPEC = "contracts/http/client-governance.yaml"


def test_bytes(label: str, length: int = 32) -> bytes:
    """Public test values, as long as needed."""
    out = b""
    while len(out) < length:
        out += hashlib.sha256(f"usir test vector: {label} {len(out)}".encode()).digest()
    return out[:length]


ROOM = "!" + ref.b64url(test_bytes("report room"))
OTHER_ROOM = "!" + ref.b64url(test_bytes("report other room"))
SENDER = "@uavoakkg7ukj2yunv:hs2.usir.test"
SEED = test_bytes("megolm signing key")
START = test_bytes("megolm ratchet", ref.RATCHET_BYTES)
SESSION_ID = ref.b64(ref.public_key(SEED))
OTHER_SESSION_ID = ref.b64(ref.public_key(test_bytes("another megolm signing key")))
ALGORITHM = "m.megolm.v1.aes-sha2"

#: Both sides of a step of each part of the ratchet, and the last index there is.
INDICES = [0, 1, 2, 255, 256, 257, 65535, 65536, 16777216, 4294967295]
#: The message edited at index 2 is the one at index 1.
EDITED, EDIT = 1, 2


def event_id(label: str) -> str:
    return "$" + ref.b64url(test_bytes(f"report event {label}"))


def text_of(index: int) -> dict[str, Any]:
    if index == EDIT:
        return {
            "msgtype": "m.text",
            "body": "* 改过的消息",
            "m.new_content": {"msgtype": "m.text", "body": "改过的消息"},
        }
    return {"msgtype": "m.text", "body": f"测试消息 {index}"}


def plaintext_with(content: dict[str, Any], room_id: str = ROOM) -> bytes:
    event = {"type": "m.room.message", "content": content, "room_id": room_id}
    return json.dumps(event, ensure_ascii=False, separators=(",", ":")).encode()


def plaintext_of(index: int, room_id: str = ROOM) -> bytes:
    return plaintext_with(text_of(index), room_id)


def odd_plaintext(value: bytes) -> bytes:
    """A message with one more field, whose value is these bytes."""
    plain = plaintext_with({**text_of(3), "org.example.more": "value"})
    return plain.replace(b'"value"', value)


def key_of(index: int) -> bytes:
    return ref.message_key(ref.ratchet_at(START, index))


def message(index: int) -> dict[str, Any]:
    ratchet = ref.ratchet_at(START, index)
    key = ref.message_key(ratchet)
    return {
        "id": f"index-{index}",
        "index": index,
        "ratchet_hex": ratchet.hex(),
        "message_key": ref.b64url(key),
        "expanded_hex": ref.expand(key).hex(),
        "plaintext": plaintext_of(index).decode(),
        "ciphertext": ref.b64(ref.encrypt(SEED, START, index, plaintext_of(index))),
    }


def stored(label: str, ciphertext: bytes | str, **content: Any) -> dict[str, Any]:
    """The server's copy of a reported event, as the client-server API shows it."""
    text = ciphertext if isinstance(ciphertext, str) else ref.b64(ciphertext)
    return {
        "type": "m.room.encrypted",
        "room_id": ROOM,
        "event_id": event_id(label),
        "sender": SENDER,
        "origin_server_ts": 1797465600000,  # 2026-12-17T00:00:00Z
        "content": {
            "algorithm": ALGORITHM,
            "session_id": SESSION_ID,
            "ciphertext": text,
            "device_id": "QWERTYUIOP",
            "sender_key": ref.b64(test_bytes("megolm sender key")),
            **content,
        },
    }


def long_varint(value: int, length: int) -> bytes:
    """A protobuf number in more bytes than it needs."""
    return bytes(value >> 7 * i & 0x7F | (0x80 if i < length - 1 else 0) for i in range(length))


def written(whole: bytes, *fields: bytes) -> bytes:
    """The same message with its fields written another way. The MAC and the signature
    stay: they cover the fields as Megolm writes them, and the app checks them so."""
    return whole[:1] + b"".join(fields) + whole[-ref.MAC_BYTES - ref.SIGNATURE_BYTES :]


def _flip(data: bytes, position: int) -> bytes:
    changed = bytearray(data)
    changed[position] ^= 0x01
    return bytes(changed)


def _check(name: str, event: dict[str, Any], key: bytes, **result: Any) -> dict[str, Any]:
    return {"id": name, "event": event, "message_key": ref.b64url(key), "result": result}


def _failed(name: str, event: dict[str, Any], key: bytes, failure: str) -> dict[str, Any]:
    return _check(name, event, key, status="failed", failure=failure)


def checks() -> list[dict[str, Any]]:
    def encrypted(index: int, plaintext: bytes | None = None) -> bytes:
        return ref.encrypt(SEED, START, index, plaintext or plaintext_of(index))

    relation = {"rel_type": "m.replace", "event_id": event_id("edited")}
    keys = ref.expand(key_of(3))
    padded = ref.pad(plaintext_of(3))
    whole = encrypted(3)
    signed = whole[: -ref.SIGNATURE_BYTES]
    # Its two fields, each with its number and type before it.
    index, field = whole[1:3], signed[3 : -ref.MAC_BYTES]
    reversed_fields = whole[:1] + field + index
    ciphertext = ref.aes_cbc(keys, padded)
    first = encrypted(0)
    unknown = (
        b"\x18\xff\x01",  # field 3, a number
        b"\x21" + bytes(8),  # field 4, 64 bits
        b"\x2a\x03abc",  # field 5, bytes
        b"\x33\x08\x07\x34",  # field 6, a group with a field 1 inside
        b"\x3d" + bytes(4),  # field 7, 32 bits
    )
    # One block more, for a length that base64 pads and that leaves bits unused.
    longer = encrypted(3, odd_plaintext(b'"0123456789"'))
    base64_padded = base64.b64encode(longer).decode("ascii")
    return [
        _check(
            "message",
            stored("message", encrypted(0)),
            key_of(0),
            status="verified",
            event_type="m.room.message",
            content=text_of(0),
        ),
        _check(
            "edited-original",
            stored("edited", encrypted(EDITED)),
            key_of(EDITED),
            status="verified",
            event_type="m.room.message",
            content=text_of(EDITED),
        ),
        _check(
            "edit",
            stored("edit", encrypted(EDIT), **{"m.relates_to": relation}),
            key_of(EDIT),
            status="verified",
            event_type="m.room.message",
            content={**text_of(EDIT), "m.relates_to": relation},
        ),
        # Not UTF-8, in the text or anywhere else: everybody sees the message, with
        # U+FFFD for the byte, so it can be reported as well.
        _check(
            "text-not-utf-8",
            stored("p", encrypted(3, plaintext_of(3).replace("消息".encode(), b"\xff"))),
            key_of(3),
            status="verified",
            event_type="m.room.message",
            content={"msgtype": "m.text", "body": "测试\ufffd 3"},
        ),
        _check(
            "another-field-not-utf-8",
            stored("q", encrypted(3, odd_plaintext(b'"\xc3"'))),
            key_of(3),
            status="verified",
            event_type="m.room.message",
            content={**text_of(3), "org.example.more": "\ufffd"},
        ),
        # Written as only a changed client does. The app opens them all the same, so
        # everybody sees them, and they can be reported as well.
        *(
            _check(
                name,
                stored(name, data),
                key_of(3),
                status="verified",
                event_type="m.room.message",
                content=text_of(3),
            )
            for name, data in {
                "fields-in-another-order": written(whole, field, index),
                "fields-twice-the-last-counts": written(
                    whole, b"\x08\x07\x12\x10" + bytes(16), index, field
                ),
                "fields-of-other-numbers": written(whole, *unknown, index, field),
                "numbers-in-more-bytes": written(
                    whole,
                    b"\x08" + long_varint(3, 10),
                    b"\x12" + long_varint(len(ciphertext), 5) + ciphertext,
                ),
                "index-past-32-bits": written(whole, b"\x08" + long_varint(2**32 + 3, 5), field),
            }.items()
        ),
        _check(
            "index-0-left-out",
            stored("u", written(first, first[3 : -ref.MAC_BYTES - ref.SIGNATURE_BYTES])),
            key_of(0),
            status="verified",
            event_type="m.room.message",
            content=text_of(0),
        ),
        _check(
            "ciphertext-with-base64-padding",
            stored("v", base64_padded),
            key_of(3),
            status="verified",
            event_type="m.room.message",
            content={**text_of(3), "org.example.more": "0123456789"},
        ),
        # The key: of another message, or changed.
        _failed("key-one-bit-changed", stored("a", whole), _flip(key_of(3), 31), "bad_mac"),
        _failed("key-of-the-message-before", stored("b", whole), key_of(2), "bad_mac"),
        _failed("key-of-the-next-message", stored("c", whole), key_of(4), "bad_mac"),
        # The message: not what the session's owner made, or not readable.
        _failed("ciphertext-changed", stored("d", _flip(whole, 20)), key_of(3), "bad_signature"),
        _failed(
            "mac-changed-and-signed-again",
            stored("e", ref.sign(SEED, signed[: -ref.MAC_BYTES], _flip(signed[-ref.MAC_BYTES :], 0))),
            key_of(3),
            "bad_mac",
        ),
        _failed(
            "session-id-of-another-session",
            stored("f", whole, session_id=OTHER_SESSION_ID),
            key_of(3),
            "bad_signature",
        ),
        _failed(
            "session-id-not-a-key",
            stored("g", whole, session_id=ref.b64(ref.public_key(SEED)[:31])),
            key_of(3),
            "bad_session_id",
        ),
        _failed(
            "another-algorithm",
            stored("h", whole, algorithm="m.olm.v1.curve25519-aes-sha2"),
            key_of(3),
            "not_megolm",
        ),
        _failed("ciphertext-not-base64", stored("i", "*" * 100), key_of(3), "not_base64"),
        # What the app does not open either: another spelling of base64, a field of
        # another type, a signature over the bytes as they were sent, or one that only
        # verifiers less strict than contracts/formats/signing.md accept.
        _failed(
            "ciphertext-with-unused-bits-set",
            stored("w", spare_bits_set(base64_padded.rstrip("="))),
            key_of(3),
            "not_base64",
        ),
        _failed(
            "session-id-with-base64-padding",
            stored("x", whole, session_id=SESSION_ID + "="),
            key_of(3),
            "bad_session_id",
        ),
        _failed(
            "index-of-another-type",
            stored("y", written(whole, b"\x0a\x01\x03", field)),
            key_of(3),
            "message_malformed",
        ),
        _failed(
            "fields-in-another-order-and-signed-so",
            stored("z", ref.sign(SEED, reversed_fields, ref.mac_of(keys, reversed_fields))),
            key_of(3),
            "bad_signature",
        ),
        _failed(
            "signature-with-r-of-small-order",
            stored("a2", signed + small_order_r_signature(SEED, signed)),
            key_of(3),
            "bad_signature",
        ),
        _failed(
            "session-id-of-small-order",
            stored("b2", signed + IDENTITY_POINT + bytes(32), session_id=ref.b64(IDENTITY_POINT)),
            key_of(3),
            "bad_signature",
        ),
        _failed(
            "another-message-version",
            stored("j", b"\x02" + whole[1:]),
            key_of(3),
            "message_version",
        ),
        # What the sender encrypted: not whole blocks, not padded, not an event of the room.
        _failed(
            "ciphertext-not-in-blocks",
            stored("n", ref.message(SEED, keys, 3, ref.aes_cbc(keys, padded)[:-1])),
            key_of(3),
            "bad_ciphertext",
        ),
        _failed(
            "plaintext-not-padded",
            stored("o", ref.message(SEED, keys, 3, ref.aes_cbc(keys, bytes(16)))),
            key_of(3),
            "bad_padding",
        ),
        _failed(
            "message-of-another-room",
            stored("k", encrypted(3, plaintext_of(3, OTHER_ROOM))),
            key_of(3),
            "other_room",
        ),
        _failed(
            "plaintext-not-json",
            stored("l", encrypted(3, b"not json")),
            key_of(3),
            "plaintext_not_json",
        ),
        # What Python reads as JSON and the app does not.
        _failed(
            "plaintext-with-nan",
            stored("r", encrypted(3, odd_plaintext(b"NaN"))),
            key_of(3),
            "plaintext_not_json",
        ),
        _failed(
            "plaintext-with-a-number-out-of-range",
            stored("s", encrypted(3, odd_plaintext(b"1e999"))),
            key_of(3),
            "plaintext_not_json",
        ),
        _failed(
            "plaintext-with-half-a-surrogate-pair",
            stored("t", encrypted(3, odd_plaintext(b'"\\ud800"'))),
            key_of(3),
            "plaintext_not_json",
        ),
        _failed(
            "plaintext-without-a-type",
            stored("m", encrypted(3, json.dumps({"room_id": ROOM}).encode())),
            key_of(3),
            "plaintext_not_event",
        ),
    ]


def spare_bits_set(text: str) -> str:
    """The same bytes written otherwise: base64 or base64url whose last character
    carries unused bits, one of them now set."""
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
    alphabet += "-_" if "-" in text or "_" in text else "+/"
    return text[:-1] + alphabet[alphabet.index(text[-1]) + 1]


def refused_keys() -> list[dict[str, Any]]:
    """Not in the format of MegolmMessageKey: 400 USIR_GOVERNANCE_EVIDENCE_INVALID."""
    key = key_of(0)
    text = ref.b64url(key)
    spare_bits = spare_bits_set(text)
    standard = ref.b64(b"\xfb\xff" + key[2:])
    return [
        {"id": "empty", "message_key": ""},
        {"id": "padded", "message_key": base64.urlsafe_b64encode(key).decode("ascii")},
        {"id": "standard-base64", "message_key": standard},
        {"id": "unused-bits-set", "message_key": spare_bits},
        {"id": "hexadecimal", "message_key": key.hex()},
        {"id": "31-bytes", "message_key": ref.b64url(key[:31])},
        {"id": "33-bytes", "message_key": ref.b64url(key + b"\x00")},
        {"id": "80-bytes", "message_key": ref.b64url(ref.expand(key))},
        {"id": "session-export", "message_key": ref.b64url(ref.export(SEED, START, 0))},
        {"id": "line-end", "message_key": text + "\n"},
    ]


def report_megolm_evidence() -> dict[str, Any]:
    return vector_file(
        "report/megolm-evidence",
        SPEC,
        "The key of one Megolm message as a report hands it over (MegolmMessageKey), and what "
        "the server says of a reported event with it (MegolmEvidence). session is what a device "
        "holds of the sender's session: session_export is its export at index 0 in Megolm's "
        "format, unpadded base64; signing_seed_hex is the sender's, only to make the messages. "
        "messages has the ratchet, the message key and its 80 expanded bytes (AES key 32, MAC "
        "key 32, IV 16) at each index. checks has the event as the server stores it, the key "
        "handed over and the result; event_type and content are what the operator sees. "
        "refused_keys are answered 400 USIR_GOVERNANCE_EVIDENCE_INVALID.",
        session={
            "room_id": ROOM,
            "session_id": SESSION_ID,
            "signing_seed_hex": SEED.hex(),
            "session_export": ref.b64(ref.export(SEED, START, 0)),
        },
        messages=[message(index) for index in INDICES],
        checks=checks(),
        refused_keys=refused_keys(),
    )


def mxc(media_id: str, server_name: str = "hs1.usir.test") -> str:
    return f"mxc://{server_name}/{media_id}"


def encrypted_file(media_id: str) -> dict[str, Any]:
    """The `file` of a message (EncryptedFile in Matrix); the key opens nothing."""
    return {
        "v": "v2",
        "url": mxc(media_id),
        "key": {
            "kty": "oct",
            "alg": "A256CTR",
            "ext": True,
            "k": ref.b64url(test_bytes(f"key of {media_id}")),
            "key_ops": ["encrypt", "decrypt"],
        },
        "iv": ref.b64(test_bytes(f"counter of {media_id}", 8) + bytes(8)),
        "hashes": {"sha256": ref.b64(test_bytes(f"hash of {media_id}"))},
    }


def _names(case_id: str, content: dict[str, Any], *files: tuple[str, str]) -> dict[str, Any]:
    listed = [{"server_name": server_name, "media_id": media_id} for server_name, media_id in files]
    return {"id": case_id, "content": content, "files": listed}


def attachments() -> list[dict[str, Any]]:
    here = "hs1.usir.test"
    longest = "a." * 124 + "example"
    text = {"msgtype": "m.text", "body": "测试消息"}
    return [
        _names("text", text),
        _names("empty", {}),
        _names(
            "picture",
            {
                "msgtype": "m.image",
                "body": "cat.jpg",
                "url": mxc("Picture"),
                "info": {"mimetype": "image/jpeg", "size": 9, "thumbnail_url": mxc("Small")},
            },
            (here, "Picture"),
            (here, "Small"),
        ),
        _names(
            "encrypted-picture",
            {
                "msgtype": "m.image",
                "body": "cat.jpg",
                "file": encrypted_file("Picture"),
                "info": {"thumbnail_file": encrypted_file("Small")},
            },
            (here, "Picture"),
            (here, "Small"),
        ),
        _names(
            "encrypted-and-not",
            {
                "msgtype": "m.file",
                "body": "a",
                "url": mxc("Plain"),
                "file": encrypted_file("Encrypted"),
                "info": {
                    "thumbnail_url": mxc("PlainSmall"),
                    "thumbnail_file": encrypted_file("EncryptedSmall"),
                },
            },
            (here, "Encrypted"),
            (here, "Plain"),
            (here, "EncryptedSmall"),
            (here, "PlainSmall"),
        ),
        _names(
            "edit",
            {
                "msgtype": "m.image",
                "body": "* b",
                "file": encrypted_file("Old"),
                "info": {"thumbnail_file": encrypted_file("Small")},
                "m.new_content": {
                    "msgtype": "m.image",
                    "body": "b",
                    "file": encrypted_file("New"),
                    "info": {"thumbnail_file": encrypted_file("Small")},
                },
                "m.relates_to": {"rel_type": "m.replace", "event_id": event_id("a picture")},
            },
            (here, "Old"),
            (here, "Small"),
            (here, "New"),
        ),
        _names("edit-of-an-edit", {"m.new_content": {"m.new_content": {"url": mxc("Deep")}}}),
        _names("picture-of-a-room", {"url": mxc("Room")}, (here, "Room")),
        _names(
            "picture-of-a-member",
            {"membership": "join", "displayname": "a", "avatar_url": mxc("Face")},
            (here, "Face"),
        ),
        _names("key-missing", {"file": {"url": mxc("NoKey")}}, (here, "NoKey")),
        _names("address-in-place-of-an-object", {"file": mxc("Address")}, (here, "Address")),
        _names("object-in-place-of-an-address", {"url": {"url": mxc("Object")}}, (here, "Object")),
        _names(
            "nothing-of-the-kind",
            {
                "url": 5,
                "file": {"url": [mxc("InList")]},
                "avatar_url": True,
                "info": [{"thumbnail_url": mxc("InList")}],
                "m.new_content": [{"url": mxc("InList")}],
            },
        ),
        _names("null", {"url": None, "file": None, "info": None, "m.new_content": None}),
        _names("in-other-places", {"body": mxc("Body"), "external_url": mxc("Elsewhere")}),
        _names("server-with-a-port", {"url": mxc("a", "hs1.usir.test:8448")}, ("hs1.usir.test:8448", "a")),
        _names("server-by-address", {"url": mxc("a", "[2001:db8::1]")}, ("[2001:db8::1]", "a")),
        _names("server-in-capitals", {"url": mxc("a", "Spam.Example")}, ("Spam.Example", "a")),
        _names("longest", {"url": mxc("b" * 255, longest)}, (longest, "b" * 255)),
        *(
            _names(f"no-address-{name}", {"url": uri})
            for name, uri in {
                "web": "https://hs1.usir.test/a.png",
                "capitals": "MXC://hs1.usir.test/a",
                "no-server": "mxc:///a",
                "no-file": "mxc://hs1.usir.test/",
                "server-only": "mxc://hs1.usir.test",
                "path": "mxc://hs1.usir.test/a/b",
                "up": "mxc://hs1.usir.test/..",
                "query": "mxc://hs1.usir.test/a?b",
                "fragment": "mxc://hs1.usir.test/a#auto",
                "escape": "mxc://hs1.usir.test/a%2Fb",
                "space-before": " mxc://hs1.usir.test/a",
                "line-end": "mxc://hs1.usir.test/a\n",
                "no-server-name": "mxc://hs1_usir/a",
                "other-letters": "mxc://hs1.usir.test/ä",
                "server-too-long": mxc("a", longest + "s" * (256 - len(longest))),
                "file-too-long": mxc("b" * 256),
            }.items()
        ),
    ]


def report_attachments() -> dict[str, Any]:
    return vector_file(
        "report/attachments",
        "contracts/http/admin-governance.yaml",
        "The files that a reported message names (viewMedia): the backend's page lists them for "
        "the operator, and the server keeps them with the report. content is what the sender "
        "wrote: file, url and avatar_url, and thumbnail_file and thumbnail_url in info, each "
        "also in m.new_content; an address, or an object with the address in url. files has "
        "each file once, in that order.",
        messages=attachments(),
    )


GENERATORS = {
    "report/megolm-evidence.json": report_megolm_evidence,
    "report/attachments.json": report_attachments,
}
