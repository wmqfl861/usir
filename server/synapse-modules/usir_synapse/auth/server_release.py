# SPDX-License-Identifier: AGPL-3.0-only
"""Reading the signed server-release manifest (contracts/formats/server-release.md).

The manifest is one line of canonical JSON, newline-terminated, with ``sig`` last, signed
by one of the project's two release keys. It is served from the project's main branch and
read on install, upgrade and the daily update check. This module turns the bytes of such a
file, and the two public keys a server trusts, into the manifest's fields, or a reason it
is refused; it downloads nothing. The ``next_keys`` chain lets a server that trusts an
older pair of keys follow the key changes made since, as server-release.md's "怎样核对" sets
out. ``install.sh`` does the same with OpenSSL; both are checked against the same vectors.

Tested against contracts/testvectors/server-release/manifest.json (the ``read`` cases).
"""

from __future__ import annotations

import re
from collections.abc import Sequence
from dataclasses import dataclass

from usir_synapse.common import signing

#: The purpose of a manifest's signature, and of a key change inside ``next_keys``.
CTX = "usir:server-release:v1"
KEYS_CTX = "usir:server-release-keys:v1"
MAX_BYTES = 64 * 1024
MAX_RELEASE = 1_000_000
_HEX64 = re.compile(r"[0-9a-f]{64}")
_HEX40 = re.compile(r"[0-9a-f]{40}")
_DATE = re.compile(r"20[0-9]{2}-[0-9]{2}-[0-9]{2}")


class ManifestError(ValueError):
    """A manifest is refused; ``reason`` is the code of the test vectors."""

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


@dataclass(frozen=True)
class Manifest:
    release: int
    #: The last release that closed a hole; 0 before the first one.
    security: int
    date: str
    commit: str
    archive_sha256: str
    archive_size: int
    install_sha256: str


def read_manifest(raw: bytes, trusted: Sequence[str]) -> Manifest:
    """The fields of the signed manifest ``raw``, for a server that trusts ``trusted`` (its
    two release public keys, base64url), or ``ManifestError`` with a vector's reason code."""
    obj = _one_line_object(raw)
    if obj.get(signing.CTX_FIELD) != CTX:
        raise ManifestError("wrong_ctx")
    _verify_chain(obj, trusted)
    return _fields(obj)


def _one_line_object(raw: bytes) -> dict:
    """The object of a one-line, newline-terminated, canonical manifest whose last field is
    ``sig``; ``ManifestError("not_a_manifest")`` for anything else."""
    if len(raw) > MAX_BYTES or not raw.endswith(b"\n") or b"\n" in raw[:-1]:
        raise ManifestError("not_a_manifest")
    try:
        obj = signing.parse_json(raw[:-1].decode("utf-8"))
    except (UnicodeDecodeError, signing.SignatureError):
        raise ManifestError("not_a_manifest") from None
    if not isinstance(obj, dict) or not isinstance(obj.get(signing.SIG_FIELD), str):
        raise ManifestError("not_a_manifest")
    try:
        canonical = signing.canonical_json(obj)
    except signing.SignatureError:
        raise ManifestError("not_a_manifest") from None
    # Canonical, and ``sig`` the last field: install.sh reads the signing input by cutting
    # the trailing ``,"sig":"…"}``, so a field sorting after ``sig`` would break it.
    if canonical != raw[:-1] or max(obj) != signing.SIG_FIELD:
        raise ManifestError("not_a_manifest")
    return obj


def _verify_chain(obj: dict, trusted: Sequence[str]) -> None:
    """Walk ``next_keys`` from the trusted pair, then check the manifest's own signature."""
    current: Sequence[str] = list(trusted)
    entries = obj.get("next_keys", [])
    if isinstance(entries, list):
        for entry in entries:
            if isinstance(entry, dict) and _verified_by_any(entry, KEYS_CTX, current):
                keys = entry.get("keys")
                if isinstance(keys, list) and all(isinstance(k, str) for k in keys):
                    current = keys
    if not _verified_by_any(obj, CTX, current):
        raise ManifestError("bad_signature")


def _verified_by_any(obj: dict, ctx: str, keys: Sequence[str]) -> bool:
    """Whether ``obj``'s signature checks out under any of ``keys`` for purpose ``ctx``."""
    for key in keys:
        try:
            signing.verify(obj, ctx, signing.decode_public_key(key))
            return True
        except signing.SignatureError:
            continue
    return False


def _fields(obj: dict) -> Manifest:
    """The manifest's fields, or ``ManifestError("bad_field")`` if one is missing or wrong."""
    release = obj.get("release")
    security = obj.get("security")
    date = obj.get("date")
    commit = obj.get("commit")
    archive_sha256 = obj.get("archive_sha256")
    archive_size = obj.get("archive_size")
    install_sha256 = obj.get("install_sha256")
    if not _is_int(release) or not 1 <= release <= MAX_RELEASE:
        raise ManifestError("bad_field")
    if not _is_int(security) or not 0 <= security <= release:
        raise ManifestError("bad_field")
    if not _is_int(archive_size) or archive_size < 0:
        raise ManifestError("bad_field")
    if not isinstance(date, str) or _DATE.fullmatch(date) is None:
        raise ManifestError("bad_field")
    if not isinstance(commit, str) or _HEX40.fullmatch(commit) is None:
        raise ManifestError("bad_field")
    if not isinstance(archive_sha256, str) or _HEX64.fullmatch(archive_sha256) is None:
        raise ManifestError("bad_field")
    if not isinstance(install_sha256, str) or _HEX64.fullmatch(install_sha256) is None:
        raise ManifestError("bad_field")
    return Manifest(
        release, security, date, commit, archive_sha256, archive_size, install_sha256
    )


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)
