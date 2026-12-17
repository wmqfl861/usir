# SPDX-License-Identifier: AGPL-3.0-only
"""Megolm, as far as checking report evidence needs it (WP10).

Written from the Megolm specification ("Megolm group ratchet" on spec.matrix.org,
Apache-2.0) and checked against messages and exports made by vodozemac
(tests/governance/fixtures/). Only the receiving side: read an exported session,
move its ratchet forward to the index of a message, check the message's Ed25519
signature and MAC, and decrypt it.

The reporter's app hands over the session exported at the index of the earliest
cited message (``MegolmEvidence`` in contracts/http/client-governance.yaml). With it
the server opens that message and every later one of the same session, never an
earlier one, as requirement R10-05 says. ``check_event`` performs the contract's
checks on the server's own copy of a cited event.

Every failure raises ``MegolmError`` with a fixed reason word: never the key, the
ciphertext or the plaintext, which must not reach a log.
"""

from __future__ import annotations

import base64
import binascii
import hmac
import json
from collections.abc import Mapping
from dataclasses import dataclass
from enum import StrEnum
from typing import Any

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, padding
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

ALGORITHM = "m.megolm.v1.aes-sha2"
ENCRYPTED = "m.room.encrypted"

EXPORT_VERSION = 1
PART_BYTES = 32
PARTS = 4
PUBLIC_KEY_BYTES = 32
EXPORT_BYTES = 1 + 4 + PARTS * PART_BYTES + PUBLIC_KEY_BYTES  # 165
MAX_INDEX = 2**32 - 1

MESSAGE_VERSION = 3
INDEX_TAG = 0x08
CIPHERTEXT_TAG = 0x12
MAC_BYTES = 8
SIGNATURE_BYTES = 64
# A cited event's ciphertext: Synapse accepts events up to 64 KiB.
MAX_MESSAGE_BYTES = 65536

KEYS_INFO = b"MEGOLM_KEYS"
AES_KEY_BYTES = 32
MAC_KEY_BYTES = 32
IV_BYTES = 16

Ratchet = tuple[bytes, bytes, bytes, bytes]


class MegolmError(Exception):
    """The key or the message fails a check. ``reason`` is a fixed word."""

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


def _b64decode(text: object, *, urlsafe: bool) -> bytes:
    """Unpadded base64 (Matrix keys and ciphertexts) or base64url (our contracts)."""
    if not isinstance(text, str) or not text.isascii():
        raise MegolmError("not_base64")
    if urlsafe and ("+" in text or "/" in text):
        raise MegolmError("not_base64")
    padded = text + "=" * (-len(text) % 4)
    try:
        return base64.b64decode(padded, altchars=b"-_" if urlsafe else None, validate=True)
    except (binascii.Error, ValueError):
        raise MegolmError("not_base64") from None


def _unpadded_b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii").rstrip("=")


def _hash(part: bytes, which: int) -> bytes:
    """H_which(part) of the specification: HMAC-SHA-256 keyed by the part over one byte."""
    return hmac.digest(part, bytes((which,)), "sha256")


def advance(ratchet: Ratchet, index: int, target: int) -> Ratchet:
    """The ratchet at ``target``, from its value at ``index``.

    Part k changes whenever the top k + 1 bytes of the index change. Going from
    ``index`` to ``target``, the highest part whose bytes differ moves first, as
    many steps as its byte grows; at the last of those steps the parts below it are
    re-seeded from it, so the lower bytes start again from zero. At most 255 steps
    per part, plus the re-seeding: 1026 HMAC computations at most, about a
    millisecond.
    """
    if not 0 <= index <= target <= MAX_INDEX:
        raise MegolmError("index_out_of_range")
    parts = list(ratchet)
    for level in range(PARTS):
        shift = 8 * (PARTS - 1 - level)
        steps = (target >> shift) - (index >> shift)
        if steps == 0:
            continue
        for _ in range(steps - 1):
            parts[level] = _hash(parts[level], level)
        seed = parts[level]
        for lower in range(level, PARTS):
            parts[lower] = _hash(seed, lower)
        index = (target >> shift) << shift
    return parts[0], parts[1], parts[2], parts[3]


@dataclass(frozen=True)
class MessageKeys:
    aes_key: bytes
    mac_key: bytes
    iv: bytes


def message_keys(ratchet: Ratchet) -> MessageKeys:
    """HKDF-SHA-256 with a zero salt over the whole ratchet, info ``MEGOLM_KEYS``."""
    derived = HKDF(
        algorithm=hashes.SHA256(),
        length=AES_KEY_BYTES + MAC_KEY_BYTES + IV_BYTES,
        salt=bytes(32),
        info=KEYS_INFO,
    ).derive(b"".join(ratchet))
    return MessageKeys(
        aes_key=derived[:AES_KEY_BYTES],
        mac_key=derived[AES_KEY_BYTES : AES_KEY_BYTES + MAC_KEY_BYTES],
        iv=derived[AES_KEY_BYTES + MAC_KEY_BYTES :],
    )


@dataclass(frozen=True)
class Message:
    index: int
    ciphertext: bytes
    authenticated: bytes  # version and payload: what the MAC covers
    mac: bytes
    signature: bytes  # over ``authenticated`` and ``mac``

    @property
    def signed(self) -> bytes:
        return self.authenticated + self.mac


def _varint(data: bytes, pos: int) -> tuple[int, int]:
    """A protobuf varint of at most 32 bits, without redundant bytes."""
    value = 0
    for count in range(5):
        if pos >= len(data):
            raise MegolmError("message_truncated")
        byte = data[pos]
        pos += 1
        value |= (byte & 0x7F) << (7 * count)
        if not byte & 0x80:
            if count > 0 and byte == 0:
                raise MegolmError("message_malformed")
            if value > MAX_INDEX:
                raise MegolmError("message_malformed")
            return value, pos
    raise MegolmError("message_malformed")


def parse_message(data: bytes) -> Message:
    """Version 3, then the index (tag 0x08) and the ciphertext (tag 0x12), each once and
    in this order as libolm and vodozemac write them, then the MAC and the signature."""
    if not SIGNATURE_BYTES + MAC_BYTES + 1 < len(data) <= MAX_MESSAGE_BYTES:
        raise MegolmError("message_size")
    if data[0] != MESSAGE_VERSION:
        raise MegolmError("message_version")
    end = len(data) - SIGNATURE_BYTES - MAC_BYTES
    body = data[:end]
    pos = 1
    if pos >= end or body[pos] != INDEX_TAG:
        raise MegolmError("message_malformed")
    index, pos = _varint(body, pos + 1)
    if pos >= end or body[pos] != CIPHERTEXT_TAG:
        raise MegolmError("message_malformed")
    length, pos = _varint(body, pos + 1)
    if length == 0 or pos + length != end:
        raise MegolmError("message_malformed")
    return Message(
        index=index,
        ciphertext=body[pos:],
        authenticated=body,
        mac=data[end : end + MAC_BYTES],
        signature=data[end + MAC_BYTES :],
    )


@dataclass(frozen=True)
class ExportedSession:
    """A session exported at ``index``: opens messages from ``index`` on."""

    index: int
    ratchet: Ratchet
    public_key: bytes

    @classmethod
    def from_bytes(cls, data: bytes) -> ExportedSession:
        if len(data) != EXPORT_BYTES:
            raise MegolmError("key_size")
        if data[0] != EXPORT_VERSION:
            raise MegolmError("key_version")
        index = int.from_bytes(data[1:5], "big")
        parts = data[5 : 5 + PARTS * PART_BYTES]
        ratchet = tuple(parts[i : i + PART_BYTES] for i in range(0, len(parts), PART_BYTES))
        public_key = data[5 + PARTS * PART_BYTES :]
        try:
            Ed25519PublicKey.from_public_bytes(public_key)
        except ValueError:
            raise MegolmError("key_invalid") from None
        return cls(index, (ratchet[0], ratchet[1], ratchet[2], ratchet[3]), public_key)

    @classmethod
    def from_b64url(cls, text: object) -> ExportedSession:
        """``session_key`` of the contract: the export in unpadded base64url."""
        return cls.from_bytes(_b64decode(text, urlsafe=True))

    def to_bytes(self) -> bytes:
        return (
            bytes([EXPORT_VERSION])
            + self.index.to_bytes(4, "big")
            + b"".join(self.ratchet)
            + self.public_key
        )

    def to_b64url(self) -> str:
        """The export as ``session_key``, for the hand-over to the room's server."""
        return base64.urlsafe_b64encode(self.to_bytes()).decode("ascii").rstrip("=")

    @property
    def session_id(self) -> str:
        """The session ID clients put in events: the public key, unpadded base64."""
        return _unpadded_b64(self.public_key)

    def decrypt(self, message: Message) -> bytes:
        """The plaintext of a message of this session at or after the export's index,
        once its signature and MAC check out."""
        if message.index < self.index:
            raise MegolmError("before_export")
        try:
            Ed25519PublicKey.from_public_bytes(self.public_key).verify(
                message.signature, message.signed
            )
        except InvalidSignature:
            raise MegolmError("bad_signature") from None
        keys = message_keys(advance(self.ratchet, self.index, message.index))
        mac = hmac.digest(keys.mac_key, message.authenticated, "sha256")[:MAC_BYTES]
        if not hmac.compare_digest(mac, message.mac):
            raise MegolmError("bad_mac")
        if len(message.ciphertext) % IV_BYTES:
            raise MegolmError("bad_ciphertext")
        decryptor = Cipher(algorithms.AES(keys.aes_key), modes.CBC(keys.iv)).decryptor()
        padded = decryptor.update(message.ciphertext) + decryptor.finalize()
        unpadder = padding.PKCS7(128).unpadder()
        try:
            return unpadder.update(padded) + unpadder.finalize()
        except ValueError:
            raise MegolmError("bad_padding") from None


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
    session: ExportedSession,
    event: Mapping[str, Any] | None,
    *,
    room_id: str,
    reporter: str,
) -> Checked:
    """The contract's checks of one cited event against the server's own copy.

    ``event`` is the stored event in the client format (None when the server does
    not have it). It must be an ``m.room.encrypted`` event in ``room_id`` that the
    reporter did not send, with algorithm m.megolm.v1.aes-sha2 and the exported
    session's ID; its signature and MAC must check out; and the room ID inside the
    plaintext must be ``room_id``, so that a ciphertext copied from another room
    does not pass.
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
    if content.get("session_id") != session.session_id:
        return Checked(Status.FAILED, "other_session")
    try:
        message = parse_message(_b64decode(content.get("ciphertext"), urlsafe=False))
        plaintext = session.decrypt(message)
    except MegolmError as e:
        return Checked(Status.FAILED, e.reason)
    try:
        decrypted = json.loads(plaintext.decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError):
        # The sender chose the plaintext; too deep a nesting ends in RecursionError.
        return Checked(Status.FAILED, "plaintext_not_json")
    if not isinstance(decrypted, dict) or not isinstance(decrypted.get("type"), str):
        return Checked(Status.FAILED, "plaintext_not_event")
    if decrypted.get("room_id") != room_id:
        return Checked(Status.FAILED, "other_room")
    return Checked(
        Status.VERIFIED,
        event={"type": decrypted["type"], "content": decrypted.get("content", {})},
    )
