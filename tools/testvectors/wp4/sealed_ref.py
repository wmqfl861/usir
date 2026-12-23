# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of encrypted records, usir-sealed-v1, and of the record key.

contracts/formats/sealed-record.md: an encryption key and a key ID derived from the
32-byte record key with HKDF-SHA256, XChaCha20-Poly1305 (libsodium's IETF
construction, through PyNaCl) under the encryption key, with the canonical JSON
{ctx, room_id, user_id} as additional data. open_record() returns the record or the
reason code of the first check that fails, in the order of the format; open_text() reads
the envelope from JSON text first, strictly. read_record_key_secret() and
read_record_key_message() read the record key with the master key it belongs to, from the
secret org.usir.record_key and from the message org.usir.device.record_key.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
from typing import Any

from nacl.bindings import (
    crypto_aead_xchacha20poly1305_ietf_decrypt,
    crypto_aead_xchacha20poly1305_ietf_encrypt,
)
from nacl.exceptions import CryptoError

import usir_ref as ref

FORMAT = "usir-sealed-v1"
FORMAT_PREFIX = "usir-sealed-v"
KEY_LABEL = b"usir-sealed-v1:key"
KID_LABEL = b"usir-sealed-v1:kid"
RECORD_KEY_BYTES = 32
KID_BYTES = 8
NONCE_BYTES = 24
TAG_BYTES = 16
FIELDS = {"v", "format", "kid", "nonce", "ciphertext"}
DM_PEER_CTX = "usir:dm-peer:v1"
MASTER_KEY_BYTES = 32
SECRET_FIELDS = {"v", "master_key", "record_key"}


def hkdf_sha256(ikm: bytes, info: bytes, length: int) -> bytes:
    """RFC 5869 with an empty salt (32 zero bytes)."""
    prk = hmac.new(bytes(32), ikm, hashlib.sha256).digest()
    out, block, counter = b"", b"", 1
    while len(out) < length:
        block = hmac.new(prk, block + info + bytes([counter]), hashlib.sha256).digest()
        out += block
        counter += 1
    return out[:length]


def encryption_key(record_key: bytes) -> bytes:
    assert len(record_key) == RECORD_KEY_BYTES
    return hkdf_sha256(record_key, KEY_LABEL, 32)


def key_id(record_key: bytes) -> bytes:
    assert len(record_key) == RECORD_KEY_BYTES
    return hkdf_sha256(record_key, KID_LABEL, KID_BYTES)


def additional_data(ctx: str, user_id: str, room_id: str) -> bytes:
    return ref.canonical_json({"ctx": ctx, "room_id": room_id, "user_id": user_id})


def seal_bytes(key: bytes, nonce: bytes, ctx: str, user_id: str, room_id: str, plaintext: bytes) -> dict[str, Any]:
    """Seal any plaintext; the test vectors also seal what a writer must not."""
    assert len(nonce) == NONCE_BYTES
    sealed = crypto_aead_xchacha20poly1305_ietf_encrypt(
        plaintext, additional_data(ctx, user_id, room_id), nonce, encryption_key(key)
    )
    return {
        "v": 1,
        "format": FORMAT,
        "kid": ref.b64url(key_id(key)),
        "nonce": ref.b64url(nonce),
        "ciphertext": ref.b64url(sealed),
    }


def seal(key: bytes, nonce: bytes, ctx: str, user_id: str, room_id: str, record: dict[str, Any]) -> dict[str, Any]:
    if not isinstance(record, dict) or record.get("room_id") != room_id:
        raise ValueError("a record is an object with the room's room_id")
    if not ref.depth_ok(record):
        raise ValueError("a record is within the limits of canonical JSON")
    return seal_bytes(key, nonce, ctx, user_id, room_id, ref.canonical_json(record))


def _strict_b64url(text: str) -> bytes | None:
    """Unpadded base64url whose unused bits are zero, or None."""
    try:
        return ref.b64url_decode(text)
    except ValueError:
        return None


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _within_limits(value: Any) -> bool:
    """The limits of canonical JSON (signing.md) on a parsed value: no floats, integers
    within +/-(2^53 - 1), valid Unicode, at most MAX_DEPTH levels. Duplicate keys only
    show in the text (open_text)."""
    try:
        ref.canonical_json(value)
    except ref.CanonicalJsonError:
        return False
    return ref.depth_ok(value)


def open_record(key: bytes, ctx: str, user_id: str, room_id: str, sealed: Any) -> dict[str, Any] | str:
    """The record, or the reason code why it cannot be read."""
    # 1. An object within the limits of canonical JSON.
    if not isinstance(sealed, dict) or not _within_limits(sealed):
        return "malformed"
    # 2. A newer format: never rewritten.
    v = sealed.get("v")
    fmt = sealed.get("format")
    if (_is_int(v) and v > 1) or (isinstance(fmt, str) and fmt.startswith(FORMAT_PREFIX) and fmt != FORMAT):
        return "newer_format"
    # 3. The fields of this format.
    if (
        set(sealed) != FIELDS
        or not _is_int(v)
        or v != 1
        or fmt != FORMAT
        or not all(isinstance(sealed[name], str) for name in ("kid", "nonce", "ciphertext"))
    ):
        return "malformed"
    # 4. and 5. The key ID: another record key is never rewritten with this one.
    kid = _strict_b64url(sealed["kid"])
    if kid is None or len(kid) != KID_BYTES:
        return "bad_encoding"
    if kid != key_id(key):
        return "other_record_key"
    # 6. The nonce and the ciphertext.
    nonce = _strict_b64url(sealed["nonce"])
    ciphertext = _strict_b64url(sealed["ciphertext"])
    if nonce is None or len(nonce) != NONCE_BYTES or ciphertext is None or len(ciphertext) < TAG_BYTES:
        return "bad_encoding"
    # 7. Authenticated for this purpose, account and room.
    try:
        plaintext = crypto_aead_xchacha20poly1305_ietf_decrypt(
            ciphertext, additional_data(ctx, user_id, room_id), nonce, encryption_key(key)
        )
    except CryptoError:
        return "bad_tag"
    # 8. A canonical JSON object.
    try:
        record = ref.parse_json(plaintext.decode("utf-8"))
        canonical = ref.canonical_json(record)
    except (UnicodeDecodeError, ref.CanonicalJsonError):
        return "not_canonical"
    if not isinstance(record, dict) or canonical != plaintext:
        return "not_canonical"
    # 9. Of this room.
    if record.get("room_id") != room_id:
        return "room_mismatch"
    return record


def open_text(key: bytes, ctx: str, user_id: str, room_id: str, text: str) -> dict[str, Any] | str:
    """open_record() of JSON text: text that does not parse strictly (signing.md, duplicate
    keys included) is malformed, the first step."""
    try:
        sealed = ref.parse_json(text)
    except ref.CanonicalJsonError:
        return "malformed"
    return open_record(key, ctx, user_id, room_id, sealed)


# ---------------------------------------------------------------------------
# The record key with the master key it belongs to: the secret and the message


def master_key_text(master_key: bytes) -> str:
    """As Matrix writes public keys: standard base64 without padding."""
    return base64.b64encode(master_key).decode("ascii").rstrip("=")


def _master_key(text: str) -> bytes | None:
    """Only what master_key_text() writes, or None."""
    if len(text) % 4 == 1:
        return None
    try:
        data = base64.b64decode(text + "=" * (-len(text) % 4), validate=True)
    except ValueError:
        return None
    return data if len(data) == MASTER_KEY_BYTES and master_key_text(data) == text else None


def _record_key(text: str) -> bytes | None:
    data = _strict_b64url(text)
    return data if data is not None and len(data) == RECORD_KEY_BYTES else None


def record_key_message(record_key: bytes, master_key: bytes) -> dict[str, Any]:
    """The content of org.usir.device.record_key; the secret holds the same fields."""
    return {"v": 1, "master_key": master_key_text(master_key), "record_key": ref.b64url(record_key)}


def record_key_secret(record_key: bytes, master_key: bytes) -> str:
    """The value of the secret org.usir.record_key."""
    return ref.canonical_json(record_key_message(record_key, master_key)).decode("utf-8")


def read_record_key_secret(text: str) -> tuple[bytes, bytes] | str:
    """The record key and the master key, or the reason code of the first check that fails."""
    # 1. An object, read strictly, within the limits of canonical JSON.
    try:
        secret = ref.parse_json(text)
    except ref.CanonicalJsonError:
        return "malformed"
    if not isinstance(secret, dict) or not _within_limits(secret):
        return "malformed"
    # 2. A later version: neither used nor rewritten.
    v = secret.get("v")
    if _is_int(v) and v > 1:
        return "unsupported_version"
    # 3. The fields of this version.
    if set(secret) != SECRET_FIELDS or not _is_int(v) or v != 1:
        return "malformed"
    if not isinstance(secret["master_key"], str) or not isinstance(secret["record_key"], str):
        return "malformed"
    # 4. Their encodings.
    record_key, master_key = _record_key(secret["record_key"]), _master_key(secret["master_key"])
    if record_key is None or master_key is None:
        return "bad_encoding"
    return record_key, master_key


def read_record_key_message(content: Any) -> tuple[bytes, bytes] | None:
    """The record key and the master key, or None: the message is ignored. Fields that the
    reader does not know do not matter, as in every event."""
    if not isinstance(content, dict) or not _is_int(content.get("v")) or content["v"] != 1:
        return None
    record_key, master_key = content.get("record_key"), content.get("master_key")
    if not isinstance(record_key, str) or not isinstance(master_key, str):
        return None
    keys = _record_key(record_key), _master_key(master_key)
    return None if keys[0] is None or keys[1] is None else (keys[0], keys[1])
