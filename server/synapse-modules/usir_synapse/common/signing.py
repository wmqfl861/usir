# SPDX-License-Identifier: AGPL-3.0-only
"""Canonical JSON and Ed25519 signatures, as contracts/formats/signing.md defines them.

Every object U社 signs is a JSON object with a fixed purpose field ``ctx`` and the
signature ``sig`` (64 bytes, base64url without padding). The signature covers the
canonical JSON of the object without ``sig``. Verifiers apply five extra rules on top
of Matrix's canonical JSON (no fractions, integers within ±(2^53−1), no duplicate keys,
valid Unicode, at most 128 levels of objects and arrays) and verify strictly:
libsodium's ``crypto_sign_verify_detached``, which rejects a non-canonical S and
small-order public keys and R values. PyNaCl wraps it, and Synapse depends on PyNaCl
already. Duplicate keys can only be seen in the JSON text: the router's body parser
refuses them (common.router), and ``parse_json`` here.

The tests check this module against contracts/testvectors/signing/.
"""

from __future__ import annotations

import base64
import json
import re
from typing import Any

import canonicaljson
import nacl.exceptions
import nacl.signing

MAX_SAFE_INTEGER = 2**53 - 1
#: Levels of objects and arrays, the outermost one counting as 1 (signing.md).
MAX_DEPTH = 128
SIG_FIELD = "sig"
CTX_FIELD = "ctx"
PUBLIC_KEY_BYTES = 32
SIGNATURE_BYTES = 64

_B64URL_RE = re.compile(r"[A-Za-z0-9_-]*")


class SignatureError(ValueError):
    """A signed object is rejected; ``reason`` is the code of the test vectors."""

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


def b64url(data: bytes) -> str:
    """Base64url without padding, the encoding of every binary field."""
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def b64url_decode(text: str) -> bytes:
    """Strict decoding: no padding, no other alphabet, no non-zero trailing bits."""
    if not isinstance(text, str) or not _B64URL_RE.fullmatch(text) or len(text) % 4 == 1:
        raise ValueError("invalid base64url")
    data = base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    if b64url(data) != text:
        raise ValueError("non-canonical base64url")
    return data


def check_limits(value: Any) -> None:
    """The limits of canonical JSON (signing.md), or ``SignatureError`` with the reason."""
    _check(value, 1)


def _check(value: Any, depth: int) -> None:
    if isinstance(value, bool) or value is None:
        return
    if isinstance(value, int):
        if not -MAX_SAFE_INTEGER <= value <= MAX_SAFE_INTEGER:
            raise SignatureError("integer_out_of_range")
        return
    if isinstance(value, float):
        raise SignatureError("float_not_allowed")
    if isinstance(value, str):
        try:
            value.encode("utf-8")
        except UnicodeEncodeError:
            raise SignatureError("invalid_unicode") from None
        return
    if isinstance(value, (list, dict)) and depth > MAX_DEPTH:
        raise SignatureError("invalid_json")
    if isinstance(value, list):
        for item in value:
            _check(item, depth + 1)
        return
    if isinstance(value, dict):
        for key, item in value.items():
            if not isinstance(key, str):
                raise SignatureError("unsupported_type")
            _check(key, depth)
            _check(item, depth + 1)
        return
    raise SignatureError("unsupported_type")


def _reject_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise SignatureError("duplicate_key")
        result[key] = value
    return result


def _reject_constant(name: str) -> Any:
    raise SignatureError("float_not_allowed")


#: Digits of the largest safe integer, 2^53 − 1: a longer integer is out of range
#: before Python converts it (which refuses more than 4300 digits with a bare ValueError).
_MAX_DIGITS = len(str(MAX_SAFE_INTEGER))


def _parse_int(text: str) -> int:
    if len(text.lstrip("-")) > _MAX_DIGITS:
        raise SignatureError("integer_out_of_range")
    return int(text)


def parse_json(text: str) -> Any:
    """Parse JSON text the way verifiers must: no duplicate keys, no NaN or Infinity, no
    integer longer than the largest safe one. Anything else that is not JSON, including
    nesting too deep for the parser, is ``invalid_json``."""
    try:
        return json.loads(
            text,
            object_pairs_hook=_reject_duplicates,
            parse_constant=_reject_constant,
            parse_int=_parse_int,
        )
    except SignatureError:
        raise
    except (ValueError, RecursionError):  # json.JSONDecodeError is a ValueError
        raise SignatureError("invalid_json") from None


def canonical_json(value: Any) -> bytes:
    """The canonical JSON of ``value``, or ``SignatureError`` when the rules forbid it."""
    check_limits(value)
    return canonicaljson.encode_canonical_json(value)


def signing_input(obj: Any) -> bytes:
    """What the signature covers: the canonical JSON of the object without ``sig``."""
    if not isinstance(obj, dict):
        raise SignatureError("not_an_object")
    if not isinstance(obj.get(CTX_FIELD), str):
        raise SignatureError("missing_ctx")
    return canonical_json({k: v for k, v in obj.items() if k != SIG_FIELD})


def decode_public_key(text: Any) -> bytes:
    """A 32-byte Ed25519 public key in base64url, or ``SignatureError("bad_public_key")``."""
    try:
        key = b64url_decode(text)
    except ValueError:
        raise SignatureError("bad_public_key") from None
    if len(key) != PUBLIC_KEY_BYTES:
        raise SignatureError("bad_public_key")
    return key


def verify(obj: Any, expected_ctx: str, public_key: bytes) -> None:
    """Check a signed object; raises ``SignatureError`` with the vectors' reason code."""
    if not isinstance(obj, dict):
        raise SignatureError("not_an_object")
    if obj.get(CTX_FIELD) != expected_ctx:
        raise SignatureError("wrong_ctx")
    sig_text = obj.get(SIG_FIELD)
    if not isinstance(sig_text, str):
        raise SignatureError("missing_sig")
    try:
        sig = b64url_decode(sig_text)
    except ValueError:
        raise SignatureError("bad_sig_encoding") from None
    if len(sig) != SIGNATURE_BYTES:
        raise SignatureError("bad_sig_encoding")
    message = signing_input(obj)
    try:
        nacl.signing.VerifyKey(public_key).verify(message, sig)
    except (nacl.exceptions.BadSignatureError, nacl.exceptions.CryptoError, ValueError):
        raise SignatureError("bad_signature") from None


def sign(obj: dict[str, Any], seed: bytes) -> dict[str, Any]:
    """A copy of ``obj`` with ``sig`` set. Used by tests; the server never signs."""
    signature = nacl.signing.SigningKey(seed).sign(signing_input(obj)).signature
    return {**obj, SIG_FIELD: b64url(signature)}


def public_key_of(seed: bytes) -> bytes:
    return bytes(nacl.signing.SigningKey(seed).verify_key)
