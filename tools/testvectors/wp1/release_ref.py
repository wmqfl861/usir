# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of contracts/formats/server-release.md.

The manifest of a server release is one line of canonical JSON whose last field is the
signature. ``write`` signs one, ``read`` finds out which keys count and checks it. Clear
rather than fast; the independent checks are tools/tests/test_testvectors_wp1.py.
"""

from __future__ import annotations

import re
from collections.abc import Sequence
from typing import Any

import usir_ref as ref

RELEASE_CTX = "usir:server-release:v1"
KEYS_CTX = "usir:server-release-keys:v1"
MAX_BYTES = 64 * 1024

SHA256 = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
DATE = re.compile(r"20[0-9]{2}-[0-9]{2}-[0-9]{2}")


class ManifestError(ValueError):
    """The manifest is refused; the text is the reason code of the test vectors."""


def write(manifest: dict[str, Any], seed: bytes) -> str:
    """The file: ``manifest`` signed with the key of ``seed``."""
    return ref.canonical_json(ref.sign(manifest, seed)).decode("utf-8") + "\n"


def change_keys(keys: Sequence[bytes], seed: bytes) -> dict[str, Any]:
    """One item of ``next_keys``: the new pair, signed by either key of the pair before."""
    return ref.sign({"ctx": KEYS_CTX, "keys": [ref.b64url(k) for k in keys]}, seed)


def read(text: str, trusted: Sequence[bytes]) -> dict[str, Any]:
    """The manifest without its signature, or ``ManifestError``."""
    if len(text.encode("utf-8")) > MAX_BYTES:
        raise ManifestError("not_a_manifest")
    try:
        signed = ref.parse_json(text)
        canonical = ref.canonical_json(signed).decode("utf-8")
    except ref.CanonicalJsonError:
        raise ManifestError("not_a_manifest") from None
    if not isinstance(signed, dict) or canonical + "\n" != text or max(signed, default="") != "sig":
        raise ManifestError("not_a_manifest")
    if signed.get("ctx") != RELEASE_CTX:
        raise ManifestError("wrong_ctx")
    keys = current_keys(signed.get("next_keys", []), trusted)
    if not any(ref.verify(signed, RELEASE_CTX, key) == "valid" for key in keys):
        raise ManifestError("bad_signature")
    if not fields_ok(signed):
        raise ManifestError("bad_field")
    return {name: value for name, value in signed.items() if name != "sig"}


def current_keys(changes: Any, trusted: Sequence[bytes]) -> list[bytes]:
    """The pair that must have signed the manifest: from the one trusted so far, over every
    later one that a key of the pair before it has signed."""
    keys = list(trusted)
    if not isinstance(changes, list):
        raise ManifestError("not_a_manifest")
    for change in changes:
        if not isinstance(change, dict) or set(change) != {"ctx", "keys", "sig"}:
            raise ManifestError("not_a_manifest")
        if any(ref.verify(change, KEYS_CTX, key) == "valid" for key in keys):
            keys = [ref.b64url_decode(key) for key in change["keys"]]
    return keys


def fields_ok(signed: dict[str, Any]) -> bool:
    """A signed manifest is what the project meant; this only finds one that it signed by
    mistake, before anything is done with half of it."""

    def text(name: str, pattern: re.Pattern[str]) -> bool:
        value = signed.get(name)
        return isinstance(value, str) and pattern.fullmatch(value) is not None

    def number(name: str, low: int) -> bool:
        value = signed.get(name)
        return isinstance(value, int) and not isinstance(value, bool) and value >= low

    return (
        text("archive_sha256", SHA256)
        and number("archive_size", 1)
        and text("commit", COMMIT)
        and text("date", DATE)
        and text("install_sha256", SHA256)
        and number("release", 1)
        and number("security", 0)
    )
