# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.auth.server_release against contracts/testvectors/server-release/manifest.json.

install.sh reads the same manifest with OpenSSL; both are kept to these vectors.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from usir_synapse.auth.server_release import Manifest, ManifestError, read_manifest

VECTORS = json.loads(
    (
        Path(__file__).resolve().parents[4]
        / "contracts"
        / "testvectors"
        / "server-release"
        / "manifest.json"
    ).read_text(encoding="utf-8")
)

_FIELDS = (
    "release",
    "security",
    "date",
    "commit",
    "archive_sha256",
    "archive_size",
    "install_sha256",
)


def test_the_vectors_are_the_expected_file() -> None:
    assert VECTORS["format"] == "usir-testvectors-v1"
    assert VECTORS["name"] == "server-release/manifest"
    assert VECTORS["read"]


@pytest.mark.parametrize("case", VECTORS["read"], ids=lambda c: c["id"])
def test_read_matches_the_vectors(case: dict[str, Any]) -> None:
    raw = case["text"].encode("utf-8")
    trusted = case["trusted"]
    if "manifest" in case:
        manifest = read_manifest(raw, trusted)
        assert isinstance(manifest, Manifest)
        for field in _FIELDS:
            assert getattr(manifest, field) == case["manifest"][field], field
    else:
        with pytest.raises(ManifestError) as caught:
            read_manifest(raw, trusted)
        assert caught.value.reason == case["error"]
