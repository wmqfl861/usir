# SPDX-License-Identifier: AGPL-3.0-only
"""Account IDs (contracts/formats/account-id.md) and device IDs.

Regular accounts get ``u`` + 16 characters of random base32; key identities get ``k`` +
32 characters derived from the root public key, the same on every server. Device IDs
are chosen by the module for every login it allows, so that the login check can tell
which device a takeover is about before the device exists.
"""

from __future__ import annotations

import base64
import hashlib
import re
import secrets

KEY_ID_LABEL = b"usir:key-id:v1"
PUBLIC_KEY_BYTES = 32
REGULAR_RANDOM_BYTES = 10
KEY_DIGEST_BYTES = 20

REGULAR_LOCALPART_RE = re.compile(r"^u[a-z2-7]{16}$")
KEY_LOCALPART_RE = re.compile(r"^k[a-z2-7]{32}$")
DEVICE_ID_RE = re.compile(r"^[A-Z2-7]{16}$")


def base32_lower(data: bytes) -> str:
    """RFC 4648 base32, lower case, without padding."""
    return base64.b32encode(data).decode("ascii").rstrip("=").lower()


def regular_localpart(random: bytes | None = None) -> str:
    random = secrets.token_bytes(REGULAR_RANDOM_BYTES) if random is None else random
    if len(random) != REGULAR_RANDOM_BYTES:
        raise ValueError(f"a regular account ID takes {REGULAR_RANDOM_BYTES} random bytes")
    return "u" + base32_lower(random)


def key_localpart(root_public_key: bytes) -> str:
    """``k`` + base32 of the first 20 bytes of SHA-256("usir:key-id:v1" || root key)."""
    if len(root_public_key) != PUBLIC_KEY_BYTES:
        raise ValueError(f"an Ed25519 public key has {PUBLIC_KEY_BYTES} bytes")
    digest = hashlib.sha256(KEY_ID_LABEL + root_public_key).digest()
    return "k" + base32_lower(digest[:KEY_DIGEST_BYTES])


def is_key_localpart(localpart: str) -> bool:
    return KEY_LOCALPART_RE.match(localpart) is not None


def new_device_id() -> str:
    """16 characters of upper-case base32 (80 random bits)."""
    return base64.b32encode(secrets.token_bytes(10)).decode("ascii")
