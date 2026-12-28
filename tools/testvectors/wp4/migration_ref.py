# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of what the two phones of a face-to-face migration say
(docs/protocol/wp4-migration.md): the frames, the signed hello, the six digits and the
names of the files that the new phone has already.

It exists to generate and check contracts/testvectors/migration/; the core library
implements the same protocol independently and is tested against the vectors.
"""

from __future__ import annotations

import hashlib
from typing import Any

import usir_ref as ref
from wp4 import identity_ref as idref

HELLO_CTX = "usir:migration:v1"
COMMIT_LABEL = b"usir:migration-commit:v1"
DIGITS_LABEL = b"usir:migration-digits:v1"
#: The largest frame of the channel (wp5-session.md), its first byte included.
MAX_FRAME_BYTES = 65_519
MAX_DATA_BYTES = MAX_FRAME_BYTES - 1
MAX_JSON_BYTES = 4096
MAX_REASON_BYTES = 64
NONCE_BYTES = 32
FILE_NAME_BYTES = 16
MAX_FILE_NAMES = MAX_DATA_BYTES // FILE_NAME_BYTES
ROLES = ("old", "new")
REASONS = ("cancelled", "not_own", "wrong_digits", "failed")

# ---------------------------------------------------------------------------
# Section 2: frames

HELLO, NONCE, READY, START, DATA, END, TAKEN, DONE, ALIVE, STOP, HAVE = range(1, 12)
_NAMES = ["hello", "nonce", "ready", "start", "data", "end", "taken", "done", "alive", "stop", "have"]
#: The counts in the JSON object of a frame.
_COUNTS = {
    START: ("about_bytes",),
    END: ("left_out", "skipped"),
    DONE: ("conversations", "files", "left_out", "messages", "room_keys", "unsent"),
}


def encode_frame(frame: dict[str, Any]) -> bytes:
    """The bytes of a frame that is given as the vectors write it: its `type`, then the
    fields of its object, `text` for a hello, or `bytes` for the others."""
    kind = _NAMES.index(frame["type"]) + 1
    if kind in _COUNTS:
        content = ref.canonical_json({key: value for key, value in frame.items() if key != "type"})
    elif kind == HELLO:
        content = frame["text"].encode()
    elif kind in (NONCE, DATA, HAVE):
        content = frame["bytes"]
    elif kind == TAKEN:
        content = frame["bytes_taken"].to_bytes(8, "big")
    elif kind == STOP:
        content = frame["reason"].encode()
    else:
        content = b""
    return bytes([kind]) + content


def _count(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def decode_frame(sent: bytes) -> dict[str, Any] | None:
    """A frame as the vectors write it; None for one that ends the migration."""
    if not sent or not 1 <= sent[0] <= len(_NAMES):
        return None
    kind, content = sent[0], sent[1:]
    frame: dict[str, Any] = {"type": _NAMES[kind - 1]}
    if kind == HELLO or kind in _COUNTS:
        try:
            text = content.decode("utf-8")
        except UnicodeDecodeError:
            return None
        if len(content) > MAX_JSON_BYTES:
            return None
        if kind == HELLO:
            return {**frame, "text": text}
        fields = idref.parse_text(text)
        if not isinstance(fields, dict) or not all(_count(fields.get(name)) for name in _COUNTS[kind]):
            return None
        frame.update({name: fields[name] for name in _COUNTS[kind]})
        if kind == DONE:
            if not isinstance(fields.get("needs_update"), bool):
                return None
            frame["needs_update"] = fields["needs_update"]
        return frame
    if kind == NONCE:
        return {**frame, "bytes": content} if len(content) == NONCE_BYTES else None
    if kind == DATA:
        return {**frame, "bytes": content} if content else None
    if kind == HAVE:
        return {**frame, "bytes": content} if content and len(content) % FILE_NAME_BYTES == 0 else None
    if kind == TAKEN:
        return {**frame, "bytes_taken": int.from_bytes(content, "big")} if len(content) == 8 else None
    if kind == STOP:
        if len(content) > MAX_REASON_BYTES or not content.isascii():
            return None
        reason = content.decode("ascii")
        return {**frame, "reason": reason if reason in REASONS else "failed"}
    return None if content else frame


# ---------------------------------------------------------------------------
# Section 3: the hello


def hello(
    private_key: bytes,
    role: str,
    user_id: str,
    handshake: bytes,
    device_id: str | None = None,
    commit: bytes | None = None,
) -> dict[str, Any]:
    """The hello of a phone, signed with the current key of a key identity or, with a
    device_id, with the key of the device."""
    obj: dict[str, Any] = {
        "v": 1,
        "ctx": HELLO_CTX,
        "role": role,
        "user_id": user_id,
        "handshake": ref.b64url(handshake),
    }
    if device_id is not None:
        obj["device_id"] = device_id
    if commit is not None:
        obj["commit"] = ref.b64url(commit)
    return ref.sign(obj, private_key)


def hello_text(obj: Any) -> str:
    return ref.canonical_json(obj).decode()


def _bytes32(value: Any) -> bytes | None:
    if not isinstance(value, str):
        return None
    try:
        data = ref.b64url_decode(value)
    except ValueError:
        return None
    return data if len(data) == 32 else None


def read_hello(
    text: str, role: str, user_id: str, handshake: bytes, device: dict[str, str] | None, public_key: bytes
) -> str:
    """"valid" or the reason code. role, user_id and handshake are what the other phone has
    to say; device is None for a key identity, else {"is": …} or {"is_not": …}."""
    obj = idref.parse_text(text)
    if not isinstance(obj, dict):
        return "malformed"
    if obj.get("ctx") != HELLO_CTX:
        return "wrong_ctx"
    version = obj.get("v")
    if isinstance(version, int) and not isinstance(version, bool) and version > 1:
        return "unsupported_version"
    if version != 1 or isinstance(version, bool):
        return "malformed"
    # Which fields it has follows from the account and from which of the two phones it is of.
    fields = {"ctx", "handshake", "role", "sig", "user_id", "v"}
    if device is not None:
        fields.add("device_id")
        if obj.get("role") == "old":
            fields.add("commit")
    if set(obj) != fields or obj["role"] not in ROLES:
        return "malformed"
    if not all(isinstance(obj[name], str) for name in fields - {"v", "sig"}):
        return "malformed"
    signed_handshake = _bytes32(obj["handshake"])
    if signed_handshake is None or ("commit" in obj and _bytes32(obj["commit"]) is None):
        return "malformed"
    if obj["role"] != role:
        return "wrong_role"
    if obj["user_id"] != user_id:
        return "wrong_account"
    if signed_handshake != handshake:
        return "wrong_handshake"
    if device is not None:
        named = obj["device_id"]
        if named != device["is"] if "is" in device else named == device["is_not"]:
            return "wrong_device"
    result = ref.verify(obj, HELLO_CTX, public_key)
    # A sig that is no text is a badly written one, as in the other formats.
    return "bad_sig_encoding" if result == "missing_sig" else result


# ---------------------------------------------------------------------------
# Section 4: the six digits


def commitment(handshake: bytes, old: bytes) -> bytes:
    return hashlib.sha256(COMMIT_LABEL + handshake + old).digest()


def digits(handshake: bytes, old: bytes, new: bytes) -> str:
    number = int.from_bytes(hashlib.sha256(DIGITS_LABEL + handshake + old + new).digest()[:8], "big")
    return f"{number % 1_000_000:06}"


def typed_digits(text: str) -> str | None:
    """The six digits in what the user typed, full-width ones included, or None."""
    found = "".join(str(int(char)) for char in text if char in "0123456789" or "\uff10" <= char <= "\uff19")
    return found if len(found) == 6 else None


# ---------------------------------------------------------------------------
# Section 5: the files that the new phone has already


def file_name(
    kind: str, conversation: str, message: str, event_id: str | None, role: str, unproven: str | None
) -> bytes:
    """What both phones call the file of a message. kind is the conversation's: in a
    channel the two may have the same message under two IDs, and only its event is the same."""
    of = event_id if kind == "channel" and event_id is not None else message
    said = {"conversation": conversation, "message": of, "small": role == "small", "unproven": unproven}
    return hashlib.sha256(ref.canonical_json(said)).digest()[:FILE_NAME_BYTES]
