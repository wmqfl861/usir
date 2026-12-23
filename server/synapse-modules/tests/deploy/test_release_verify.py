# SPDX-License-Identifier: AGPL-3.0-only
"""install.sh's openssl verify of a signed release manifest, against the same vectors as
the module's reader (contracts/testvectors/server-release/manifest.json).

install.sh need only agree on accept/reject; the exact reason is the module's to report
(ManifestError.reason). The two are the two halves of ADR 0022, item 6.
"""

from __future__ import annotations

import json
from typing import Any

import pytest

from tests.deploy.scripts import ROOT, bash

VECTORS = json.loads(
    (ROOT / "contracts" / "testvectors" / "server-release" / "manifest.json").read_text(
        encoding="utf-8"
    )
)
_VERIFY = (
    "release_unb64",
    "release_pubkey_pem",
    "release_verify_sig",
    "release_signing_input",
    "release_sig_value",
    "release_verified",
    "verify_manifest",
)


def accepts(text: str, trusted: list[str]) -> bool:
    keys = " ".join(f"'{key}'" for key in trusted)
    result = bash(
        "install.sh",
        _VERIFY,
        f'RELEASE_KEYS=({keys})\nm=$(cat)\nif verify_manifest "$m"; then echo OK; else echo NO; fi',
        stdin=text,
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() in {"OK", "NO"}, result.stdout
    return result.stdout.strip() == "OK"


@pytest.mark.parametrize("case", VECTORS["read"], ids=lambda c: c["id"])
def test_install_sh_agrees_with_the_module(case: dict[str, Any]) -> None:
    if "manifest" in case:
        assert accepts(case["text"], case["trusted"]), "should be accepted"
    else:
        assert not accepts(case["text"], case["trusted"]), f"should be refused ({case['error']})"
