# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of contracts/formats/android-release.md.

``read`` is what the app of the website does with the text it gets: it finds out which key
counts, checks the signature with it, and only then looks at what the list says. Clear rather
than fast; the independent checks are tools/tests/test_testvectors_wp9.py.
"""

from __future__ import annotations

import re
from typing import Any
from urllib.parse import urlsplit

import usir_ref as ref

RELEASE_CTX = "usir:android-release:v1"
NEXT_KEY_CTX = "usir:release-key-rotation:v1"
MAX_BYTES = 64 * 1024
MAX_NEXT_KEYS = 16
MAX_NAME = 64
MAX_NOTES = 4000

SHA256 = re.compile(r"[0-9a-f]{64}")
#: 32 and 64 bytes in base64url without padding, and no other bits set in the last letter.
PUBLIC_KEY = re.compile(r"[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]")
SIGNATURE = re.compile(r"[A-Za-z0-9_-]{85}[AQgw]")


class ListError(ValueError):
    """The list is refused; the text is the reason code of the test vectors."""


def write(release: dict[str, Any], seed: bytes) -> str:
    """The file: ``release`` signed with the key of ``seed``."""
    return ref.canonical_json(ref.sign(release, seed)).decode("utf-8")


def change_key(public_key: bytes, seed: bytes, ts: int) -> dict[str, Any]:
    """One item of ``next_keys``: the new key, signed by the one before it."""
    change = {
        "v": 1,
        "ctx": NEXT_KEY_CTX,
        "public_key": ref.b64url(public_key),
        "ts": ts,
    }
    return ref.sign(change, seed)


def read(text: str, trusted: bytes) -> tuple[bytes, dict[str, Any]]:
    """The key that has signed the list, which the app trusts from now on, and the list without
    its signature; or ``ListError``."""
    if len(text.encode("utf-8")) > MAX_BYTES:
        raise ListError("not_a_list")
    try:
        signed = ref.parse_json(text)
        ref.canonical_json(signed)
    except ref.CanonicalJsonError:
        raise ListError("not_a_list") from None
    if not isinstance(signed, dict):
        raise ListError("not_a_list")
    if signed.get("ctx") != RELEASE_CTX:
        raise ListError("wrong_ctx")
    key = current_key(signed.get("next_keys"), trusted)
    if ref.verify(signed, RELEASE_CTX, key) != "valid":
        raise ListError("bad_signature")
    if not fields_ok(signed):
        raise ListError("bad_field")
    return key, {name: value for name, value in signed.items() if name != "sig"}


def current_key(changes: Any, trusted: bytes) -> bytes:
    """The key that must have signed the list: from the one trusted so far, over every later one
    that the key before it has signed."""
    if changes is None:
        return trusted
    if not isinstance(changes, list) or not 1 <= len(changes) <= MAX_NEXT_KEYS:
        raise ListError("not_a_list")
    if not all(change_ok(change) for change in changes):
        raise ListError("not_a_list")
    key = trusted
    for change in changes:
        if ref.verify(change, NEXT_KEY_CTX, key) == "valid":
            key = ref.b64url_decode(change["public_key"])
    return key


def number(fields: dict[str, Any], name: str, low: int) -> bool:
    value = fields.get(name)
    return isinstance(value, int) and not isinstance(value, bool) and value >= low


def matches(fields: dict[str, Any], name: str, pattern: re.Pattern[str]) -> bool:
    value = fields.get(name)
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def text(fields: dict[str, Any], name: str, most: int) -> bool:
    value = fields.get(name)
    return isinstance(value, str) and value.strip() != "" and len(value) <= most


def change_ok(change: Any) -> bool:
    return (
        isinstance(change, dict)
        and number(change, "v", 1)
        and number(change, "ts", 0)
        and matches(change, "public_key", PUBLIC_KEY)
        and matches(change, "sig", SIGNATURE)
    )


def fields_ok(signed: dict[str, Any]) -> bool:
    """A signed list is what the project meant; this only finds one that it signed by mistake,
    before anything is done with half of it."""
    notes = signed.get("notes")
    return (
        number(signed, "v", 1)
        and number(signed, "version_code", 1)
        and number(signed, "min_version_code", 1)
        and signed["min_version_code"] <= signed["version_code"]
        and ("min_sdk" not in signed or number(signed, "min_sdk", 1))
        and text(signed, "version_name", MAX_NAME)
        and address_ok(signed.get("url"))
        and matches(signed, "sha256", SHA256)
        and number(signed, "size", 1)
        and number(signed, "ts", 0)
        and isinstance(notes, dict)
        and all(text(notes, language, MAX_NOTES) for language in {"zh-Hans", "en"} | set(notes))
    )


def address_ok(url: Any) -> bool:
    """An https address without a name to log in with and without a fragment."""
    if not isinstance(url, str) or re.fullmatch(r"https://[!-~]+", url) is None:
        return False
    parts = urlsplit(url)
    return bool(parts.hostname) and "@" not in parts.netloc and "#" not in url
