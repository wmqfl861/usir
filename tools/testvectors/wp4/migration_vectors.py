# SPDX-License-Identifier: AGPL-3.0-only
"""The cases of contracts/testvectors/migration/; generators.py lists the files.

The bytes of a frame are a list of pieces, as in backup_vectors.py. All seeds and keys are
public test values, never to be used for anything real.
"""

from __future__ import annotations

import hashlib
from typing import Any

import usir_ref as ref
from generate import vector_file
from wp4 import identity_ref as idref
from wp4 import migration_ref as mref
from wp4.backup_vectors import pieces

SPEC = "docs/protocol/wp4-migration.md"
SERVER = "hs1.usir.test"
REGULAR = f"@uaaaaaaaaaaaaaaaa:{SERVER}"
OLD_DEVICE = "AAAAAAAAAAAAAAAA"
NEW_DEVICE = "NEWPHONENEWPHONE"
THIRD_DEVICE = "THIRDTHIRDTHIRD2"


def _test_bytes(label: str) -> bytes:
    return hashlib.sha256(f"usir test vector: migration {label}".encode()).digest()


class Key:
    """An Ed25519 key that signs a hello: the identity key of a seed, or the key of a device."""

    def __init__(self, name: str, seed: bytes | None = None) -> None:
        self.name = name
        self.private = idref.identity_signing_seed(seed) if seed else _test_bytes(name)
        self.public = ref.public_key(self.private)

    def section(self) -> dict[str, str]:
        return {"id": self.name, "seed": ref.b64url(self.private), "public_key": ref.b64url(self.public)}


CURRENT = Key("identity key", _test_bytes("seed")[:16])
SUPERSEDED = Key("superseded identity key", _test_bytes("old seed")[:16])
OLD_PHONE = Key("old phone")
NEW_PHONE = Key("new phone")
THIRD_PHONE = Key("third phone")
IDENTITY = ref.user_id(ref.key_localpart(CURRENT.public), SERVER)

HANDSHAKE = _test_bytes("handshake")
OTHER_HANDSHAKE = _test_bytes("another handshake")
OLD_NONCE = _test_bytes("number of the old phone")
NEW_NONCE = _test_bytes("number of the new phone")
COMMIT = mref.commitment(HANDSHAKE, OLD_NONCE)


def _case(case_id: str, note: str | None = None, **fields: Any) -> dict[str, Any]:
    return {"id": case_id, **({"note": note} if note else {}), **fields}


# ---------------------------------------------------------------------------
# migration/hello.json


def migration_hello() -> dict[str, Any]:
    def said(case_id: str, key: Key, role: str, user_id: str, **more: Any) -> dict[str, Any]:
        obj = mref.hello(key.private, role, user_id, HANDSHAKE, **more)
        fields: dict[str, Any] = {"key": key.name, "role": role, "user_id": user_id, "handshake": ref.b64url(HANDSHAKE)}
        if "device_id" in more:
            fields["device_id"] = more["device_id"]
        if "commit" in more:
            fields["commit"] = ref.b64url(more["commit"])
        return _case(case_id, **fields, text=mref.hello_text(obj))

    made = [
        said("key-identity-old", CURRENT, "old", IDENTITY),
        said("key-identity-new", CURRENT, "new", IDENTITY),
        said("regular-old", OLD_PHONE, "old", REGULAR, device_id=OLD_DEVICE, commit=COMMIT),
        said("regular-new", NEW_PHONE, "new", REGULAR, device_id=NEW_DEVICE),
    ]

    # What each phone waits for: (role, account, device, key of the server or of the seed).
    of_old_identity = ("old", IDENTITY, None, CURRENT)
    of_new_identity = ("new", IDENTITY, None, CURRENT)
    of_old_phone = ("old", REGULAR, {"is_not": NEW_DEVICE}, OLD_PHONE)
    of_new_phone = ("new", REGULAR, {"is": NEW_DEVICE}, NEW_PHONE)
    read: list[dict[str, Any]] = []

    def check(case_id: str, waits: tuple[str, str, Any, Key], sent: Any, note: str | None = None) -> None:
        role, user_id, device, key = waits
        text = sent if isinstance(sent, str) else mref.hello_text(sent)
        result = mref.read_hello(text, role, user_id, HANDSHAKE, device, key.public)
        case = _case(
            case_id,
            note,
            text=text,
            role=role,
            user_id=user_id,
            handshake=ref.b64url(HANDSHAKE),
            device=device,
            public_key=ref.b64url(key.public),
            result=result,
        )
        if result == "valid" and device is not None and role == "old":
            case["commit"] = idref.parse_text(text)["commit"]
        read.append(case)

    def signed(key: Key, obj: dict[str, Any], **changes: Any) -> dict[str, Any]:
        """A copy with fields changed (None takes one away), signed again."""
        changed = {k: v for k, v in {**obj, **changes}.items() if v is not None and k != "sig"}
        return ref.sign(changed, key.private)

    identity = mref.hello(CURRENT.private, "old", IDENTITY, HANDSHAKE)
    old = mref.hello(OLD_PHONE.private, "old", REGULAR, HANDSHAKE, OLD_DEVICE, COMMIT)
    new = mref.hello(NEW_PHONE.private, "new", REGULAR, HANDSHAKE, NEW_DEVICE)

    check("key-identity-old", of_old_identity, identity)
    check("key-identity-new", of_new_identity, mref.hello(CURRENT.private, "new", IDENTITY, HANDSHAKE))
    check("regular-old", of_old_phone, old)
    check("regular-new", of_new_phone, new)
    spaced = mref.hello_text(identity).replace(",", ", ").replace(":", ": ", 1)
    check("with-spaces", of_old_identity, spaced, "Read strictly, and signed is the canonical form of what is read.")

    check("same-role", of_new_identity, identity, "What a phone said, sent back to it.")
    check("same-role-regular", of_new_phone, old)
    check("other-account", of_old_identity, signed(CURRENT, identity, user_id=REGULAR))
    check(
        "other-server",
        of_old_identity,
        signed(CURRENT, identity, user_id=IDENTITY.replace(SERVER, "hs2.usir.test")),
        "The same key on another server is another account.",
    )
    check(
        "other-channel",
        of_old_identity,
        mref.hello(CURRENT.private, "old", IDENTITY, OTHER_HANDSHAKE),
        "Somebody between two channels passes on what the old phone says.",
    )
    check("superseded-key", of_old_identity, mref.hello(SUPERSEDED.private, "old", IDENTITY, HANDSHAKE))
    check("changed-after-signing", of_old_identity, {**mref.hello(CURRENT.private, "new", IDENTITY, HANDSHAKE), "role": "old"})
    check("this-phone", of_old_phone, signed(OLD_PHONE, old, device_id=NEW_DEVICE), "The new phone is no old one.")
    check("not-the-phone-of-the-code", of_new_phone, signed(THIRD_PHONE, new, device_id=THIRD_DEVICE))
    check("key-of-another-device", of_new_phone, signed(THIRD_PHONE, new))
    check("padded-signature", of_old_identity, {**identity, "sig": identity["sig"] + "=="})
    check("short-signature", of_old_identity, {**identity, "sig": identity["sig"][:-2]})
    check("signature-not-text", of_old_identity, {**identity, "sig": 1})

    check("wrong-ctx", of_old_identity, signed(CURRENT, identity, ctx=idref.LOGIN_CTX))
    check("no-ctx", of_old_identity, {k: v for k, v in identity.items() if k != "ctx"})
    check("version-2", of_old_identity, signed(CURRENT, identity, v=2))
    check("version-2-with-more", of_old_identity, signed(CURRENT, identity, v=2, model="phone"))
    check("version-0", of_old_identity, signed(CURRENT, identity, v=0))
    check("version-text", of_old_identity, signed(CURRENT, identity, v="1"))

    check("device-of-a-key-identity", of_old_identity, signed(CURRENT, identity, device_id=OLD_DEVICE))
    check("commit-of-a-key-identity", of_old_identity, signed(CURRENT, identity, commit=ref.b64url(COMMIT)))
    check("no-device", of_new_phone, signed(NEW_PHONE, new, device_id=None))
    check("no-commit", of_old_phone, signed(OLD_PHONE, old, commit=None), "Without it the digits prove nothing.")
    check("commit-of-the-new-phone", of_new_phone, signed(NEW_PHONE, new, commit=ref.b64url(COMMIT)))
    check("short-commit", of_old_phone, signed(OLD_PHONE, old, commit=ref.b64url(COMMIT[:31])))
    check("another-field", of_old_identity, signed(CURRENT, identity, ts=1797465600000))
    check("no-account", of_old_identity, signed(CURRENT, identity, user_id=None))
    check("no-signature", of_old_identity, {k: v for k, v in identity.items() if k != "sig"})
    check("another-role", of_old_identity, signed(CURRENT, identity, role="both"))
    check("role-not-text", of_old_identity, signed(CURRENT, identity, role=["old"]))
    check("account-not-text", of_old_identity, signed(CURRENT, identity, user_id=1))
    check("device-not-text", of_new_phone, signed(NEW_PHONE, new, device_id=1))
    check("short-handshake", of_old_identity, signed(CURRENT, identity, handshake=ref.b64url(HANDSHAKE[:31])))
    check("padded-handshake", of_old_identity, signed(CURRENT, identity, handshake=ref.b64url(HANDSHAKE) + "="))

    text = mref.hello_text(identity)
    check("field-twice", of_old_identity, text.replace('"role":"old"', '"role":"new","role":"old"'))
    check("float", of_old_identity, text.replace('"v":1', '"v":1.0'))
    check("not-an-object", of_old_identity, f"[{text}]")
    check("not-json", of_old_identity, text[:-1])
    check("nothing", of_old_identity, "")

    return vector_file(
        "migration/hello",
        SPEC,
        "The first message of each phone in a face-to-face migration (usir:migration:v1). keys: Ed25519 keys, "
        "written as in signing/ed25519.json. made: what a phone sends, byte by byte. read: what the other one "
        "makes of a text; role, user_id and handshake are what it waits for, public_key is the key that has "
        "to have signed: the current key of a key identity, or the one the server names for the device in the "
        "text. device: null for a key identity; is: the device of the QR code, which the old phone waits for; "
        "is_not: the new phone, which waits for any other. Every result but valid ends the connection; the "
        "reason codes are for the tests. commit is what the old phone is bound to for the digits, see "
        "migration/digits.json.",
        keys=[key.section() for key in (CURRENT, SUPERSEDED, OLD_PHONE, NEW_PHONE, THIRD_PHONE)],
        made=made,
        read=read,
    )


# ---------------------------------------------------------------------------
# migration/digits.json


def migration_digits() -> dict[str, Any]:
    zeros = bytes(32)
    # The first number of the old phone whose digits begin with a zero.
    short = next(n for n in (bytes([i]) * 32 for i in range(256)) if mref.digits(zeros, n, zeros).startswith("00"))
    cases = [
        _case(
            case_id,
            note,
            handshake=ref.b64url(handshake),
            old=ref.b64url(old),
            new=ref.b64url(new),
            commit=ref.b64url(mref.commitment(handshake, old)),
            digits=mref.digits(handshake, old, new),
        )
        for case_id, note, handshake, old, new in [
            ("hello", "The commit of migration/hello.json.", HANDSHAKE, OLD_NONCE, NEW_NONCE),
            ("other-channel", None, OTHER_HANDSHAKE, OLD_NONCE, NEW_NONCE),
            ("other-new", None, HANDSHAKE, OLD_NONCE, OLD_NONCE),
            ("swapped", "The numbers are not interchangeable.", HANDSHAKE, NEW_NONCE, OLD_NONCE),
            ("zeros", None, zeros, zeros, zeros),
            ("leading-zeros", "The digits are six, whatever the number is.", zeros, short, zeros),
        ]
    ]
    typed = [
        _case(case_id, note, text=text, digits=mref.typed_digits(text))
        for case_id, note, text in [
            ("plain", None, "012345"),
            ("spaced", None, " 012 345 "),
            ("dashed", None, "012-345"),
            ("full-width", "As a Chinese keyboard types them.", "０１２３４５"),
            ("mixed", None, "０12\u3000345。"),
            ("five", None, "01234"),
            ("seven", None, "0123456"),
            ("none", None, "digits"),
            ("empty", None, ""),
            ("other-digits", "Digits of other scripts are not read.", "٠١٢٣٤٥"),
        ]
    ]
    return vector_file(
        "migration/digits",
        SPEC,
        "The six digits of a face-to-face migration for an account without a key identity. handshake is the "
        "handshake hash of the channel, old and new are the random numbers of the two phones, commit is what "
        "the hello of the old phone is bound to. typed: the digits in what the user types, null when they are "
        "not six, which does not count as a try.",
        cases=cases,
        typed=typed,
    )


# ---------------------------------------------------------------------------
# migration/frames.json


def migration_frames() -> dict[str, Any]:
    def shown(frame: dict[str, Any]) -> dict[str, Any]:
        return {**frame, "bytes": pieces(frame["bytes"])} if "bytes" in frame else frame

    everything = {
        "conversations": 2,
        "files": 5,
        "left_out": 4,
        "messages": 700,
        "needs_update": True,
        "room_keys": 31,
        "unsent": 1,
    }
    frames = [
        _case(case_id, None, sent=pieces(mref.encode_frame(frame)), frame=shown(frame))
        for case_id, frame in [
            ("hello", {"type": "hello", "text": "{}"}),
            ("nonce", {"type": "nonce", "bytes": NEW_NONCE}),
            ("ready", {"type": "ready"}),
            ("start", {"type": "start", "about_bytes": 4_390_000_000}),
            ("start-unknown", {"type": "start", "about_bytes": 0}),
            ("data", {"type": "data", "bytes": b"manifest.json"}),
            ("data-one-byte", {"type": "data", "bytes": b"\0"}),
            ("data-largest", {"type": "data", "bytes": b"\x07" * mref.MAX_DATA_BYTES}),
            ("end", {"type": "end", "left_out": 3, "skipped": 2}),
            ("taken", {"type": "taken", "bytes_taken": 4_390_000_000}),
            ("done", {"type": "done", **everything}),
            ("alive", {"type": "alive"}),
            *((f"stop-{reason}", {"type": "stop", "reason": reason}) for reason in mref.REASONS),
            ("have", {"type": "have", "bytes": _name("picture") + _name("small")}),
            ("have-most", {"type": "have", "bytes": b"\x07" * mref.FILE_NAME_BYTES * mref.MAX_FILE_NAMES}),
        ]
    ]

    def read_as(case_id: str, sent: bytes, note: str | None = None) -> dict[str, Any]:
        frame = mref.decode_frame(sent)
        assert frame is not None, case_id
        return _case(case_id, note, sent=pieces(sent), frame=shown(frame))

    start = b'\x04{"about_bytes":9}'
    done = mref.encode_frame({"type": "done", **everything})
    read = [
        read_as("start-says-more", b'\x04{"about_bytes":9,"model":[1,{}]}', "A later version may add fields."),
        read_as("start-with-spaces", b'\x04{ "about_bytes" : 9 }'),
        read_as("end-says-more", b'\x06{"left_out":0,"skipped":0,"why":"space"}'),
        read_as("done-says-more", done[:-1] + b',"zebra":null}'),
        read_as("stop-other-reason", b"\x0abattery_low", "A reason that nobody knows is failed."),
        read_as("stop-without-reason", b"\x0a"),
        read_as("stop-longest-reason", b"\x0a" + b"x" * mref.MAX_REASON_BYTES),
        read_as("hello-longest", b"\x01" + b" " * mref.MAX_JSON_BYTES, "It is a frame; what it says is refused later."),
    ]

    def refused(case_id: str, sent: bytes, note: str | None = None) -> dict[str, Any]:
        assert mref.decode_frame(sent) is None, case_id
        return _case(case_id, note, sent=pieces(sent))

    def done_without(field: str) -> bytes:
        return mref.encode_frame({"type": "done", **{k: v for k, v in everything.items() if k != field}})

    refusals = [
        refused("empty", b""),
        refused("type-0", b"\0"),
        refused("type-12", b"\x0c", "New frames come with a new version of the QR code."),
        refused("nonce-short", b"\x02" + NEW_NONCE[:31]),
        refused("nonce-long", b"\x02" + NEW_NONCE + b"\0"),
        refused("ready-with-content", b"\x03\0"),
        refused("start-empty", b"\x04"),
        refused("start-not-an-object", b"\x04[9]"),
        refused("start-without-count", b"\x04{}"),
        refused("start-negative", b'\x04{"about_bytes":-1}'),
        refused("start-float", b'\x04{"about_bytes":9.0}'),
        refused("start-too-large", b'\x04{"about_bytes":9007199254740992}'),
        refused("start-count-as-text", b'\x04{"about_bytes":"9"}'),
        refused("start-count-as-bool", b'\x04{"about_bytes":true}'),
        refused("start-twice", b'\x04{"about_bytes":9,"about_bytes":9}'),
        refused("start-too-long", start[:-1] + b" " * mref.MAX_JSON_BYTES + b"}"),
        refused("data-empty", b"\x05"),
        refused("end-empty", b"\x06"),
        refused("end-without-counts", b"\x06{}"),
        refused("end-without-left-out", b'\x06{"skipped":0}'),
        refused("end-without-skipped", b'\x06{"left_out":0}'),
        refused("taken-short", b"\x07" + bytes(7)),
        refused("taken-long", b"\x07" + bytes(9)),
        refused("done-without-unsent", done_without("unsent")),
        refused("done-without-files", done_without("files")),
        refused("done-update-as-number", done.replace(b"true", b"1")),
        refused("alive-with-content", b"\x09\0"),
        refused("stop-too-long", b"\x0a" + b"x" * (mref.MAX_REASON_BYTES + 1)),
        refused("stop-not-ascii", b"\x0a\xe5\x81\x9c"),
        refused("hello-not-utf-8", b"\x01\xff"),
        refused("hello-too-long", b"\x01" + b" " * (mref.MAX_JSON_BYTES + 1)),
        refused("have-nothing", b"\x0b", "Whoever has nothing does not say so."),
        refused("have-half-a-name", b"\x0b" + _name("picture") + _name("small")[:8]),
    ]
    return vector_file(
        "migration/frames",
        SPEC,
        "The frames of a face-to-face migration, as pieces: {\"text\": …} is UTF-8, {\"hex\": …, \"times\": n} "
        "repeats bytes. frames: written and read the same way. read: what others may send, and what it is. "
        "refused: a frame that ends the migration. The bytes of have are the names of files, 16 bytes each, "
        "see migration/files.json.",
        frames=frames,
        read=read,
        refused=refusals,
    )


# ---------------------------------------------------------------------------
# migration/files.json

DIRECT = "dm-1"
CHANNEL = f"channel/!aaaaaaaaaaaaaaaaaa:{SERVER}"


def _name(role: str) -> bytes:
    return mref.file_name("direct", DIRECT, "m1", None, role, None)


def migration_files() -> dict[str, Any]:
    cases = [
        _case(
            case_id,
            note,
            kind=kind,
            conversation=conversation,
            message=message,
            event_id=event_id,
            role=role,
            unproven=unproven,
            name=mref.file_name(kind, conversation, message, event_id, role, unproven).hex(),
        )
        for case_id, note, kind, conversation, message, event_id, role, unproven in [
            ("direct", None, "direct", DIRECT, "m1", None, "picture", None),
            ("direct-small", "A message has two at most.", "direct", DIRECT, "m1", None, "small", None),
            ("direct-voice", "The message says which it is.", "direct", DIRECT, "m1", None, "voice", None),
            ("direct-document", None, "direct", DIRECT, "m1", None, "document", None),
            ("direct-with-event", "Both phones have the ID, and the server names the event.", "direct", DIRECT, "m1", "$event", "picture", None),
            ("direct-other-message", None, "direct", DIRECT, "m2", None, "picture", None),
            ("direct-other-conversation", None, "direct", "dm-2", "m1", None, "picture", None),
            ("channel", None, "channel", CHANNEL, "m1", "$event", "picture", None),
            ("channel-other-id", "The same message on the phone that sent it, and on another one.", "channel", CHANNEL, "$event", "$event", "picture", None),
            ("channel-small", None, "channel", CHANNEL, "m1", "$event", "small", None),
            ("channel-not-sent-yet", None, "channel", CHANNEL, "m1", None, "picture", None),
            ("direct-in-doubt", "Where somebody vouches for the message, it may have another file.", "direct", DIRECT, "m1", None, "picture", "doubt"),
            ("direct-from-an-old-backup", None, "direct", DIRECT, "m1", None, "picture", "old_backup"),
            ("channel-in-doubt", None, "channel", CHANNEL, "m1", "$event", "small", "doubt"),
            ("escapes", "Canonical JSON, in UTF-8.", "direct", "\"\\\n会话", "消息\u2028\U0001f600", None, "picture", None),
        ]
    ]
    return vector_file(
        "migration/files",
        SPEC,
        "What the two phones of a face-to-face migration call the file of a message, so that the old one leaves "
        "out what the new one has: 16 bytes, as hex. kind is the conversation's, the other fields are those of "
        "the file in a backup.",
        cases=cases,
    )


GENERATORS = {
    "migration/files.json": migration_files,
    "migration/hello.json": migration_hello,
    "migration/digits.json": migration_digits,
    "migration/frames.json": migration_frames,
}
