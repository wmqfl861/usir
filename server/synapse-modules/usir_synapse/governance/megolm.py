# SPDX-License-Identifier: AGPL-3.0-only
"""Megolm, as far as checking report evidence needs it (WP10).

Written from the Megolm specification ("Megolm group ratchet" on spec.matrix.org,
Apache-2.0) and checked against messages made by vodozemac
(tests/governance/fixtures/) and the samples the app's core library reads as well
(contracts/testvectors/report/). Only what opening one message takes: its key, its
Ed25519 signature and MAC, and its ciphertext.

The reporter's app hands over one key for each cited message (``MegolmMessageKey`` in
contracts/http/client-governance.yaml): the 32 bytes Megolm extracts from the ratchet
at that message, before it expands them into the AES key, the MAC key and the IV. The
ratchet cannot be computed from them, so they open that message and no other, as
requirement R10-05 says. The session's public key comes from the stored event, never
from the reporter. ``check_event`` performs the contract's checks on the server's own
copy of a cited event.

Every failure raises ``MegolmError`` with a fixed reason word: never the key, the
ciphertext or the plaintext, which must not reach a log.
"""

from __future__ import annotations

import base64
import binascii
import hmac
import json
import math
import re
from collections.abc import Mapping
from dataclasses import dataclass, field
from enum import StrEnum
from typing import Any, NoReturn

import nacl.exceptions
import nacl.signing
from cryptography.hazmat.primitives import hashes, padding
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.kdf.hkdf import HKDFExpand

ALGORITHM = "m.megolm.v1.aes-sha2"
ENCRYPTED = "m.room.encrypted"

RELATES_TO = "m.relates_to"

MESSAGE_KEY_BYTES = 32
#: 32 bytes in unpadded base64url, the two unused bits of the last character zero.
MESSAGE_KEY_RE = re.compile(r"[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]")
PUBLIC_KEY_BYTES = 32
MAX_INDEX = 2**32 - 1
#: Matrix allows no longer event types.
MAX_TYPE_BYTES = 255

MESSAGE_VERSION = 3
# The two fields of a message, as protobuf writes their number and type.
INDEX_TAG = 0x08
CIPHERTEXT_TAG = 0x12
# As deep as the app's protobuf library (prost) follows groups in groups.
MAX_GROUPS = 100
MAC_BYTES = 8
SIGNATURE_BYTES = 64
# A cited event's ciphertext: Synapse accepts events up to 64 KiB.
MAX_MESSAGE_BYTES = 65536

KEYS_INFO = b"MEGOLM_KEYS"
AES_KEY_BYTES = 32
MAC_KEY_BYTES = 32
IV_BYTES = 16


class MegolmError(Exception):
    """The key or the message fails a check. ``reason`` is a fixed word."""

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


def _b64encode(data: bytes) -> str:
    """Unpadded base64, as Matrix writes session IDs and ciphertexts."""
    return base64.b64encode(data).decode("ascii").rstrip("=")


def _b64decode(text: object) -> bytes:
    """Base64 with or without its padding, and with no other spelling, as for the app."""
    if not isinstance(text, str) or not text.isascii():
        raise MegolmError("not_base64")
    try:
        data = base64.b64decode(text + "=" * (-len(text) % 4), validate=True)
    except (binascii.Error, ValueError):
        raise MegolmError("not_base64") from None
    if _b64encode(data) != text.rstrip("="):  # bits left over that are not zero
        raise MegolmError("not_base64")
    return data


def session_public_key(session_id: object) -> nacl.signing.VerifyKey:
    """The key that signs a session's messages: its ID is that key in unpadded base64.

    It verifies strictly, as the app does and contracts/formats/signing.md asks for: a
    key or an R of small order, which OpenSSL would take, is no valid signature."""
    try:
        data = _b64decode(session_id)
    except MegolmError:
        data = b""
    if len(data) != PUBLIC_KEY_BYTES or _b64encode(data) != session_id:
        raise MegolmError("bad_session_id")
    return nacl.signing.VerifyKey(data)


@dataclass(frozen=True)
class Message:
    index: int
    ciphertext: bytes
    authenticated: bytes  # version, index and ciphertext as Megolm writes them
    mac: bytes  # over ``authenticated``
    signature: bytes  # over ``authenticated`` and ``mac``

    @property
    def signed(self) -> bytes:
        return self.authenticated + self.mac


def _varint(data: bytes, pos: int) -> tuple[int, int]:
    """A protobuf varint of up to 64 bits, and the position after it."""
    value = 0
    for count in range(10):
        if pos >= len(data):
            raise MegolmError("message_truncated")
        byte = data[pos]
        pos += 1
        value |= (byte & 0x7F) << (7 * count)
        if byte < 0x80 and value < 2**64:
            return value, pos
    raise MegolmError("message_malformed")


def _encode_varint(value: int) -> bytes:
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def _tag(data: bytes, pos: int) -> tuple[int, int]:
    """The number and type of the next field, and the position after them."""
    tag, pos = _varint(data, pos)
    if not 1 << 3 <= tag < 2**32:  # numbers start at 1
        raise MegolmError("message_malformed")
    return tag, pos


def _skip(data: bytes, pos: int, tag: int) -> int:
    """The position after a field that a Megolm message does not have."""
    groups: list[int] = []
    while True:
        number, wire_type = tag >> 3, tag & 0x07
        if wire_type == 4 and groups and groups[-1] == number:  # the end of a group
            groups.pop()
        elif len(groups) == MAX_GROUPS:
            raise MegolmError("message_malformed")
        elif wire_type == 0:  # a varint
            _, pos = _varint(data, pos)
        elif wire_type == 1:  # 64 bits
            pos += 8
        elif wire_type == 2:  # bytes, after their length
            length, pos = _varint(data, pos)
            pos += length
        elif wire_type == 3:  # a group: fields up to an end with the same number
            groups.append(number)
        elif wire_type == 5:  # 32 bits
            pos += 4
        else:
            raise MegolmError("message_malformed")
        if not groups:
            return pos
        tag, pos = _tag(data, pos)


def parse_message(data: bytes) -> Message:
    """Version 3, the index and the ciphertext as protobuf fields, the MAC and the
    signature.

    The fields are read exactly as the app reads them (vodozemac, with prost): in any
    order, the last one where one comes twice, fields of other numbers left out, and of
    an index past 32 bits the lower 32. The MAC and the signature cover the two fields
    as Megolm writes them (``authenticated``), however they arrived. Reading them more
    strictly would let a sender write messages that everybody sees and nobody can
    report.
    """
    if not SIGNATURE_BYTES + MAC_BYTES + 1 < len(data) <= MAX_MESSAGE_BYTES:
        raise MegolmError("message_size")
    if data[0] != MESSAGE_VERSION:
        raise MegolmError("message_version")
    end = len(data) - SIGNATURE_BYTES - MAC_BYTES
    fields = data[:end]
    index, ciphertext = 0, b""
    pos = 1
    while pos < end:
        tag, pos = _tag(fields, pos)
        if tag == INDEX_TAG:
            index, pos = _varint(fields, pos)
        elif tag == CIPHERTEXT_TAG:
            length, pos = _varint(fields, pos)
            ciphertext, pos = fields[pos : pos + length], pos + length
        elif tag >> 3 in (INDEX_TAG >> 3, CIPHERTEXT_TAG >> 3):  # of another type
            raise MegolmError("message_malformed")
        else:
            pos = _skip(fields, pos, tag)
        if pos > end:
            raise MegolmError("message_truncated")
    if not ciphertext:
        raise MegolmError("message_malformed")
    index &= MAX_INDEX
    return Message(
        index=index,
        ciphertext=ciphertext,
        authenticated=bytes((MESSAGE_VERSION, INDEX_TAG))
        + _encode_varint(index)
        + bytes((CIPHERTEXT_TAG,))
        + _encode_varint(len(ciphertext))
        + ciphertext,
        mac=data[end : end + MAC_BYTES],
        signature=data[end + MAC_BYTES :],
    )


@dataclass(frozen=True)
class MessageKey:
    """``MegolmMessageKey`` of the contract. Opens one message."""

    # Left out of the repr, so that no log or traceback shows it.
    secret: bytes = field(repr=False)

    def __post_init__(self) -> None:
        if len(self.secret) != MESSAGE_KEY_BYTES:
            raise MegolmError("key_size")

    @classmethod
    def from_b64url(cls, text: object) -> MessageKey:
        """``message_key``, in the one spelling the contract allows."""
        if not isinstance(text, str) or MESSAGE_KEY_RE.fullmatch(text) is None:
            raise MegolmError("key_format")
        return cls(base64.urlsafe_b64decode(text + "="))

    def to_b64url(self) -> str:
        """``message_key``, for the hand-over to the room's server."""
        return base64.urlsafe_b64encode(self.secret).decode("ascii").rstrip("=")

    def decrypt(self, message: Message, signer: nacl.signing.VerifyKey) -> bytes:
        """The plaintext of ``message``, once its signature by ``signer`` and its MAC
        check out."""
        try:
            signer.verify(message.signed, message.signature)
        except nacl.exceptions.BadSignatureError:
            raise MegolmError("bad_signature") from None
        # HKDF-SHA-256, its second half: the secret is what the first half extracts.
        length = AES_KEY_BYTES + MAC_KEY_BYTES + IV_BYTES
        keys = HKDFExpand(hashes.SHA256(), length, KEYS_INFO).derive(self.secret)
        aes_key, mac_key = keys[:AES_KEY_BYTES], keys[AES_KEY_BYTES:-IV_BYTES]
        mac = hmac.digest(mac_key, message.authenticated, "sha256")[:MAC_BYTES]
        if not hmac.compare_digest(mac, message.mac):
            raise MegolmError("bad_mac")
        if len(message.ciphertext) % IV_BYTES:
            raise MegolmError("bad_ciphertext")
        decryptor = Cipher(algorithms.AES(aes_key), modes.CBC(keys[-IV_BYTES:])).decryptor()
        padded = decryptor.update(message.ciphertext) + decryptor.finalize()
        unpadder = padding.PKCS7(128).unpadder()
        try:
            return unpadder.update(padded) + unpadder.finalize()
        except ValueError:
            raise MegolmError("bad_padding") from None


def _no_constant(name: str) -> NoReturn:
    raise ValueError("not JSON")  # NaN and Infinity, which Python would take


def _float(text: str) -> float:
    value = float(text)
    if math.isinf(value):
        raise ValueError("out of range")
    return value


def _int(text: str) -> int | float:
    """Past 64 bits a float, as for the app; int() refuses very long ones."""
    return int(text) if len(text) < 20 else _float(text)


_DECODER = json.JSONDecoder(parse_int=_int, parse_float=_float, parse_constant=_no_constant)


def parse_plaintext(plaintext: bytes) -> Any:
    """The JSON of a plaintext, as the app reads it (matrix-sdk-crypto, serde_json).

    Its sender chose it. A byte that is not UTF-8 counts as U+FFFD: otherwise one such
    byte would keep a message that everybody sees out of every report. What the app
    cannot read either is no JSON here: NaN, numbers out of range, and half of a
    surrogate pair.
    """
    try:
        value = _DECODER.decode(plaintext.decode("utf-8", errors="replace"))
        json.dumps(value, ensure_ascii=False).encode("utf-8")  # half of a pair fails here
    except (ValueError, RecursionError):
        # Too deep a nesting ends in RecursionError.
        raise MegolmError("plaintext_not_json") from None
    return value


class Status(StrEnum):
    VERIFIED = "verified"
    FAILED = "failed"
    NOT_FOUND = "not_found"


@dataclass(frozen=True)
class Checked:
    status: Status
    # Why it failed, a fixed word for the operator's view; None when verified.
    reason: str | None = None
    # The decrypted event (type and content), only when verified.
    event: Mapping[str, Any] | None = None


def check_event(
    key: MessageKey,
    event: Mapping[str, Any] | None,
    *,
    room_id: str,
    reporter: str,
) -> Checked:
    """The contract's checks of one cited event against the server's own copy.

    ``event`` is the stored event in the client format (None when the server does
    not have it). It must be an ``m.room.encrypted`` event in ``room_id`` that the
    reporter did not send, with algorithm m.megolm.v1.aes-sha2; its signature must be
    valid under the public key its session ID is, and its MAC under ``key``; and the
    room ID inside the plaintext must be ``room_id``, so that a ciphertext copied from
    another room does not pass.
    """
    if event is None or event.get("room_id") != room_id:
        return Checked(Status.NOT_FOUND, "no_such_event")
    if event.get("sender") == reporter:
        return Checked(Status.FAILED, "own_event")
    content = event.get("content")
    if event.get("type") != ENCRYPTED or not isinstance(content, Mapping):
        return Checked(Status.FAILED, "not_encrypted")
    if content.get("algorithm") != ALGORITHM:
        return Checked(Status.FAILED, "not_megolm")
    try:
        signer = session_public_key(content.get("session_id"))
        message = parse_message(_b64decode(content.get("ciphertext")))
        decrypted = parse_plaintext(key.decrypt(message, signer))
    except MegolmError as e:
        return Checked(Status.FAILED, e.reason)
    event_type = decrypted.get("type") if isinstance(decrypted, dict) else None
    if not isinstance(event_type, str) or not 0 < len(event_type.encode()) <= MAX_TYPE_BYTES:
        return Checked(Status.FAILED, "plaintext_not_event")
    if decrypted.get("room_id") != room_id:
        return Checked(Status.FAILED, "other_room")
    revealed = decrypted.get("content", {})
    relation = content.get(RELATES_TO)
    if relation is not None and isinstance(revealed, dict):
        # Relations stay in the clear, for the servers; clients add them back, too.
        revealed = {RELATES_TO: relation, **revealed}
    return Checked(Status.VERIFIED, event={"type": event_type, "content": revealed})
