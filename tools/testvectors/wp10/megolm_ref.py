# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of the Megolm messages in a report's evidence.

The definitions are the Megolm specification ("Megolm group ratchet",
spec.matrix.org) and MegolmEvidence and MegolmMessageKey in
contracts/http/client-governance.yaml. This is the sending side with the ratchet, as
the app's core library has it, and the key it hands over for one message; the
server's checks are in server/synapse-modules/usir_synapse/governance/megolm.py. It
only makes the test vectors: readable rather than fast, not for production use.
"""

from __future__ import annotations

import base64
import hashlib
import hmac

from cryptography.hazmat.primitives import hashes, padding, serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.kdf.hkdf import HKDFExpand

PARTS = 4
PART_BYTES = 32
RATCHET_BYTES = PARTS * PART_BYTES
MAX_INDEX = 2**32 - 1
KEYS_INFO = b"MEGOLM_KEYS"
KEYS_BYTES = 80  # AES-256 key 32, HMAC-SHA-256 key 32, IV 16
MAC_BYTES = 8
SIGNATURE_BYTES = 64
MESSAGE_VERSION = 3
EXPORT_VERSION = 1


def b64(data: bytes) -> str:
    """Unpadded base64: session IDs, ciphertexts and exports in Matrix."""
    return base64.b64encode(data).decode("ascii").rstrip("=")


def b64url(data: bytes) -> str:
    """Unpadded base64url: binary values in the U社 contracts."""
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


# ---------------------------------------------------------------------------
# The ratchet


def _h(part: bytes, which: int) -> bytes:
    """H_which: HMAC-SHA-256 keyed by the part over the byte ``which``."""
    return hmac.new(part, bytes([which]), hashlib.sha256).digest()


def ratchet_at(start: bytes, index: int) -> bytes:
    """R_index from R_0.

    Part k moves when the top k + 1 bytes of the index change. So the parts are moved
    from the first to the last, each as many steps as its byte of the index says; the
    last of those steps also seeds the parts after it. A part whose byte is zero stays
    as the part before it left it.
    """
    if len(start) != RATCHET_BYTES or not 0 <= index <= MAX_INDEX:
        raise ValueError("ratchet or index")
    parts = [start[i : i + PART_BYTES] for i in range(0, RATCHET_BYTES, PART_BYTES)]
    for level, steps in enumerate(index.to_bytes(PARTS, "big")):
        for step in range(steps):
            seed = parts[level]
            parts[level] = _h(seed, level)
            if step == steps - 1:
                for lower in range(level + 1, PARTS):
                    parts[lower] = _h(seed, lower)
    return b"".join(parts)


# ---------------------------------------------------------------------------
# The keys of one message


def message_key(ratchet: bytes) -> bytes:
    """MegolmMessageKey: what HKDF-SHA-256 extracts from the ratchet (RFC 5869, 2.2)."""
    if len(ratchet) != RATCHET_BYTES:
        raise ValueError("ratchet")
    return hmac.new(bytes(32), ratchet, hashlib.sha256).digest()


def expand(key: bytes) -> bytes:
    """AES key, MAC key and IV of the message, 80 bytes (RFC 5869, 2.3)."""
    return HKDFExpand(algorithm=hashes.SHA256(), length=KEYS_BYTES, info=KEYS_INFO).derive(key)


# ---------------------------------------------------------------------------
# Messages and exports


def public_key(seed: bytes) -> bytes:
    return (
        Ed25519PrivateKey.from_private_bytes(seed)
        .public_key()
        .public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    )


def _varint(value: int) -> bytes:
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def pad(plaintext: bytes) -> bytes:
    """PKCS#7, to whole blocks of 16 bytes."""
    padder = padding.PKCS7(128).padder()
    return padder.update(plaintext) + padder.finalize()


def aes_cbc(keys: bytes, padded: bytes) -> bytes:
    """The ciphertext of a padded plaintext under the 80 bytes of its message."""
    encryptor = Cipher(algorithms.AES(keys[:32]), modes.CBC(keys[64:])).encryptor()
    return encryptor.update(padded) + encryptor.finalize()


def mac_of(keys: bytes, authenticated: bytes) -> bytes:
    """The start of HMAC-SHA-256 with the MAC key of the message's 80 bytes."""
    return hmac.new(keys[32:64], authenticated, hashlib.sha256).digest()[:MAC_BYTES]


def sign(seed: bytes, authenticated: bytes, mac: bytes) -> bytes:
    """The whole message: version and fields, MAC, and the signature over both."""
    signed = authenticated + mac
    return signed + Ed25519PrivateKey.from_private_bytes(seed).sign(signed)


def message(seed: bytes, keys: bytes, index: int, ciphertext: bytes) -> bytes:
    """A Megolm message (version 3): the index and a ciphertext, MAC and signature."""
    authenticated = (
        bytes([MESSAGE_VERSION, 0x08])
        + _varint(index)
        + b"\x12"
        + _varint(len(ciphertext))
        + ciphertext
    )
    return sign(seed, authenticated, mac_of(keys, authenticated))


def encrypt(seed: bytes, start: bytes, index: int, plaintext: bytes) -> bytes:
    """The message at ``index`` of the session that ``seed`` and ``start`` make."""
    keys = expand(message_key(ratchet_at(start, index)))
    return message(seed, keys, index, aes_cbc(keys, pad(plaintext)))


def export(seed: bytes, start: bytes, index: int) -> bytes:
    """The session as Megolm exports it at ``index``: what a device holds of another's
    session, and what vodozemac reads as ``ExportedSessionKey``."""
    return (
        bytes([EXPORT_VERSION])
        + index.to_bytes(4, "big")
        + ratchet_at(start, index)
        + public_key(seed)
    )
