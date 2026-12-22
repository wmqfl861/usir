# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of the formats covered by the first test vectors.

This module is the executable form of contracts/formats/account-id.md,
contracts/formats/signing.md and contracts/formats/oidc-nonce.md. It exists to
generate and check contracts/testvectors/; product code in Rust, Python and
TypeScript implements the same formats independently and is tested against the
vectors, never against this module.
"""

from __future__ import annotations

import base64
import hashlib
import json
import json.decoder
import json.scanner
import re
from typing import Any

import canonicaljson
import nacl.exceptions
import nacl.signing

# ---------------------------------------------------------------------------
# Encodings


def b64url(data: bytes) -> str:
    """Base64url without padding (the encoding of every binary field)."""
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


_B64URL_RE = re.compile(r"^[A-Za-z0-9_-]*$")


def b64url_decode(text: str) -> bytes:
    """Strict decoding: no padding, no other alphabet, no non-zero trailing bits."""
    if not _B64URL_RE.match(text) or len(text) % 4 == 1:
        raise ValueError("invalid base64url")
    data = base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    if b64url(data) != text:
        raise ValueError("non-canonical base64url")
    return data


def base32_lower(data: bytes) -> str:
    """RFC 4648 base32, lowercase, without padding."""
    return base64.b32encode(data).decode("ascii").rstrip("=").lower()


# ---------------------------------------------------------------------------
# Account IDs (contracts/formats/account-id.md)

REGULAR_RANDOM_BYTES = 10
KEY_ID_LABEL = b"usir:key-id:v1"
KEY_ID_DIGEST_BYTES = 20

# Lower case only: one server has one way to be written, and account IDs and server
# names are compared byte by byte. These are for fullmatch: "$" also matches before a
# newline at the end.
_SERVER_NAME_RE = re.compile(r"([a-z0-9.-]+|\[[0-9a-f:.]+\])(:[0-9]{1,5})?")
_REGULAR_RE = re.compile(r"@u([a-z2-7]{16}):(.+)", re.DOTALL)
_KEY_RE = re.compile(r"@k([a-z2-7]{32}):(.+)", re.DOTALL)


def server_name_ok(server_name: str) -> bool:
    return len(server_name) <= 255 and _SERVER_NAME_RE.fullmatch(server_name) is not None


def regular_localpart(random_bytes: bytes) -> str:
    if len(random_bytes) != REGULAR_RANDOM_BYTES:
        raise ValueError("regular account IDs use exactly 10 random bytes")
    return "u" + base32_lower(random_bytes)


def key_id_digest(root_public_key: bytes) -> bytes:
    if len(root_public_key) != 32:
        raise ValueError("an Ed25519 public key has 32 bytes")
    return hashlib.sha256(KEY_ID_LABEL + root_public_key).digest()[:KEY_ID_DIGEST_BYTES]


def key_localpart(root_public_key: bytes) -> str:
    return "k" + base32_lower(key_id_digest(root_public_key))


def user_id(localpart: str, server_name: str) -> str:
    if not server_name_ok(server_name):
        raise ValueError("invalid_server_name")
    return f"@{localpart}:{server_name}"


def parse_account_id(text: str) -> dict[str, str]:
    """Classify a U社 account ID. Raises ValueError with a reason code."""
    for kind, pattern in (("regular", _REGULAR_RE), ("key", _KEY_RE)):
        m = pattern.fullmatch(text)
        if m:
            if not server_name_ok(m.group(2)):
                raise ValueError("invalid_server_name")
            if len(text) > 255:
                raise ValueError("too_long")
            return {"kind": kind, "id_part": m.group(1), "server_name": m.group(2)}
    raise ValueError("not_a_usir_account_id")


# ---------------------------------------------------------------------------
# Canonical JSON and signatures (contracts/formats/signing.md)

MAX_SAFE_INTEGER = 2**53 - 1
# Objects and arrays nest at most this deep, the outermost being level 1; deeper is
# not JSON at all (reason invalid_json).
MAX_DEPTH = 128
# 2^53 - 1 has 16 digits and JSON integers have no leading zeros, so a longer one is
# out of range without converting it. Python refuses to convert more than 4300 digits
# (sys.get_int_max_str_digits) and would raise a bare ValueError.
_MAX_SAFE_DIGITS = len(str(MAX_SAFE_INTEGER))
_OUT_OF_RANGE = MAX_SAFE_INTEGER + 1


class CanonicalJsonError(ValueError):
    """Raised with a reason code when a value cannot be canonicalised."""


def _check(value: Any) -> None:
    if isinstance(value, bool) or value is None:
        return
    if isinstance(value, int):
        if not -MAX_SAFE_INTEGER <= value <= MAX_SAFE_INTEGER:
            raise CanonicalJsonError("integer_out_of_range")
        return
    if isinstance(value, float):
        raise CanonicalJsonError("float_not_allowed")
    if isinstance(value, str):
        try:
            value.encode("utf-8")
        except UnicodeEncodeError as e:
            raise CanonicalJsonError("invalid_unicode") from e
        return
    if isinstance(value, list):
        for item in value:
            _check(item)
        return
    if isinstance(value, dict):
        for key, item in value.items():
            _check(key)
            _check(item)
        return
    raise CanonicalJsonError("unsupported_type")


def depth_ok(value: Any, level: int = 1) -> bool:
    """Objects and arrays nest at most MAX_DEPTH levels, the outermost being level 1."""
    if isinstance(value, dict):
        return level <= MAX_DEPTH and all(depth_ok(item, level + 1) for item in value.values())
    if isinstance(value, list):
        return level <= MAX_DEPTH and all(depth_ok(item, level + 1) for item in value)
    return True


def _reject_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise CanonicalJsonError("duplicate_key")
        result[key] = value
    return result


def _reject_constant(name: str) -> Any:
    raise CanonicalJsonError("float_not_allowed")


def _parse_int(text: str) -> int:
    # Not rejected here: a stand-in just out of range, with its sign, which _check
    # reports where it stands. The faults then come in the order of the core library's
    # parser, which the review thread's differential tests compare: syntax first, then
    # the order in the text.
    if len(text.lstrip("-")) > _MAX_SAFE_DIGITS:
        return -_OUT_OF_RANGE if text.startswith("-") else _OUT_OF_RANGE
    return int(text)


def parse_json(text: str) -> Any:
    """Parse JSON text the way verifiers must: no duplicate keys, no NaN or Infinity,
    at most MAX_DEPTH levels.

    Every rejection is a CanonicalJsonError with a reason code, never another exception.
    The levels are counted while reading, so the 129th level is reported where it opens,
    before any fault after it, as the core library's parser does. An integer too long to
    convert comes back as +/-(2^53), out of range, for canonical_json to reject.
    """
    decoder = json.JSONDecoder(
        object_pairs_hook=_reject_duplicates,
        parse_constant=_reject_constant,
        parse_int=_parse_int,
    )
    level = 0

    def counted(parse: Any) -> Any:
        def parse_counted(*args: Any) -> Any:
            nonlocal level
            level += 1
            if level > MAX_DEPTH:
                raise CanonicalJsonError("invalid_json")
            try:
                return parse(*args)
            finally:
                level -= 1

        return parse_counted

    decoder.parse_object = counted(json.decoder.JSONObject)
    decoder.parse_array = counted(json.decoder.JSONArray)
    # Only the pure Python scanner calls the two above; the C one parses them itself.
    decoder.scan_once = json.scanner.py_make_scanner(decoder)
    try:
        return decoder.decode(text)
    except CanonicalJsonError:
        raise
    except (ValueError, RecursionError) as e:  # json.JSONDecodeError is a ValueError
        raise CanonicalJsonError("invalid_json") from e


def canonical_json(value: Any) -> bytes:
    """The canonical JSON of a value within the limits of signing.md.

    The nesting limit is checked where JSON is read (parse_json) and verified (verify),
    not here: the generators sign objects nested deeper to make vectors that verifiers
    must reject (tools/testvectors/wp4, the identity declarations' depth-129).
    """
    _check(value)
    return canonicaljson.encode_canonical_json(value)


SIG_FIELD = "sig"
CTX_FIELD = "ctx"


def signing_input(obj: dict[str, Any]) -> bytes:
    if not isinstance(obj, dict):
        raise CanonicalJsonError("not_an_object")
    if not isinstance(obj.get(CTX_FIELD), str):
        raise CanonicalJsonError("missing_ctx")
    return canonical_json({k: v for k, v in obj.items() if k != SIG_FIELD})


def sign(obj: dict[str, Any], seed: bytes) -> dict[str, Any]:
    """Return a copy of obj with its sig field set."""
    key = nacl.signing.SigningKey(seed)
    signature = key.sign(signing_input(obj)).signature
    return {**obj, SIG_FIELD: b64url(signature)}


def public_key(seed: bytes) -> bytes:
    return bytes(nacl.signing.SigningKey(seed).verify_key)


def verify(obj: dict[str, Any], expected_ctx: str, key: bytes) -> str:
    """Return "valid" or the reason code why the signature is rejected."""
    if not isinstance(obj, dict):
        return "not_an_object"
    if obj.get(CTX_FIELD) != expected_ctx:
        return "wrong_ctx"
    sig_text = obj.get(SIG_FIELD)
    if not isinstance(sig_text, str):
        return "missing_sig"
    try:
        sig = b64url_decode(sig_text)
    except ValueError:
        return "bad_sig_encoding"
    if len(sig) != 64:
        return "bad_sig_encoding"
    if not depth_ok(obj):
        return "invalid_json"
    try:
        message = signing_input(obj)
    except CanonicalJsonError as e:
        return str(e)
    try:
        # libsodium's crypto_sign_verify_detached: rejects non-canonical S and
        # small-order public keys, the same checks as ed25519-dalek's verify_strict.
        nacl.signing.VerifyKey(key).verify(message, sig)
    except (nacl.exceptions.BadSignatureError, nacl.exceptions.CryptoError, ValueError):
        return "bad_signature"
    return "valid"


# ---------------------------------------------------------------------------
# Third-party login nonce (contracts/formats/oidc-nonce.md)

OIDC_NONCE_LABEL = b"usir:oidc-nonce:v1"
SERVER_NONCE_BYTES = 32


def oidc_nonce_preimage(server_nonce: bytes, server_name: str) -> bytes:
    if len(server_nonce) != SERVER_NONCE_BYTES:
        raise ValueError("the server nonce has 32 bytes")
    if not server_name_ok(server_name):
        raise ValueError("invalid_server_name")
    return OIDC_NONCE_LABEL + server_nonce + server_name.encode("utf-8")


def oidc_nonce(server_nonce: bytes, server_name: str) -> str:
    return b64url(hashlib.sha256(oidc_nonce_preimage(server_nonce, server_name)).digest())
