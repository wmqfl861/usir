# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of how a device knows a recovery key or recovery password again,
contracts/formats/identity.md, "用过的恢复口令".

check_value() works out the check value of a key of Matrix secret storage as the Matrix
specification has it (m.secret_storage.v1.aes-hmac-sha2), password_key() makes a recovery
password into such a key, and recovery_key_text() writes a key as a recovery key.
read_storage_keys_secret() reads the secret org.usir.storage_keys, read_storage_keys() the
same as the message org.usir.device.record_key has it.
"""

from __future__ import annotations

import hashlib
import hmac
import json
from typing import Any

import usir_ref as ref
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from wp4.identity_ref import hkdf_sha256

BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
RECOVERY_KEY_PREFIX = bytes([0x8B, 0x01])
MAX_ITERATIONS = 1_000_000


def recovery_key_text(key: bytes) -> str:
    """The 32 bytes with a prefix and a parity byte in base58, in groups of four."""
    raw = RECOVERY_KEY_PREFIX + key
    parity = 0
    for byte in raw:
        parity ^= byte
    number, text = int.from_bytes(raw + bytes([parity]), "big"), ""
    while number:
        number, digit = divmod(number, 58)
        text = BASE58[digit] + text
    return " ".join(text[at : at + 4] for at in range(0, len(text), 4))


def password_key(password: str, salt: str, iterations: int) -> bytes:
    return hashlib.pbkdf2_hmac("sha512", password.encode("utf-8"), salt.encode("utf-8"), iterations, 32)


def check_value(key: bytes, iv: bytes) -> bytes:
    """32 zero bytes, encrypted as a secret with an empty name would be."""
    keys = hkdf_sha256(key, b"", 64)
    encryptor = Cipher(algorithms.AES(keys[:32]), modes.CTR(iv)).encryptor()
    return hmac.new(keys[32:], encryptor.update(bytes(32)) + encryptor.finalize(), hashlib.sha256).digest()


def storage_keys_secret(*keys: dict[str, Any]) -> str:
    return ref.canonical_json({"v": 1, "keys": list(keys)}).decode("utf-8")


def _is_key(key: Any) -> bool:
    if not isinstance(key, dict) or not all(isinstance(key.get(name), str) for name in ("iv", "mac")):
        return False
    passphrase = key.get("passphrase")
    if passphrase is not None and not (
        isinstance(passphrase, dict)
        and isinstance(passphrase.get("salt"), str)
        and type(passphrase.get("iterations")) is int
        and passphrase["iterations"] >= 0
    ):
        return False
    identity = key.get("identity")
    if key.get("from") == "used":
        return isinstance(identity, str)
    return key.get("from") == "shown" and (identity is None or isinstance(identity, str))


def read_storage_keys_secret(text: str) -> list[dict[str, Any]] | str:
    """The keys, or why the secret says nothing."""
    try:
        return read_storage_keys(json.loads(text))
    except json.JSONDecodeError:
        return "malformed"


def read_storage_keys(known: Any) -> list[dict[str, Any]] | str:
    """The keys, or why it says nothing."""
    if not isinstance(known, dict) or type(known.get("v")) is not int or known["v"] < 1:
        return "malformed"
    if known["v"] > 1:
        return "unsupported_version"
    if not isinstance(known.get("keys"), list) or not all(_is_key(key) for key in known["keys"]):
        return "malformed"
    fields = ("iv", "mac", "passphrase", "from", "identity")
    return [{name: key[name] for name in fields if key.get(name) is not None} for key in known["keys"]]
