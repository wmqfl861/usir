# SPDX-License-Identifier: AGPL-3.0-only
"""The options of usir_synapse.auth: login token lifetime, identity key, email."""

from __future__ import annotations

import base64
from pathlib import Path
from typing import Any

import pytest

from usir_synapse.auth.service import parse_config

KEY = base64.b64encode(bytes(range(32))).decode()
EMAIL = {"smtp_host": "smtp.example.org", "from": "codes@example.org"}


def test_nothing_configured() -> None:
    config = parse_config({})
    assert (config.identity_key, config.email) == (None, None)


def test_inline_key_and_email() -> None:
    config = parse_config({"identity_key": KEY, "email": EMAIL})
    assert config.identity_key is not None
    assert config.email is not None and config.email.host == "smtp.example.org"


def test_the_key_from_a_file(tmp_path: Path) -> None:
    path = tmp_path / "identity.key"
    path.write_text(KEY + "\n", encoding="ascii")
    from_file = parse_config({"identity_key_path": str(path)}).identity_key
    inline = parse_config({"identity_key": KEY}).identity_key
    assert from_file is not None and inline is not None
    assert from_file.fingerprint == inline.fingerprint


@pytest.mark.parametrize(
    ("raw", "message"),
    [
        ({"email": EMAIL}, "needs identity_key"),
        ({"identity_key": KEY, "identity_key_path": "/x"}, "not both"),
        ({"identity_key_path": "/nonexistent/identity.key"}, "cannot be read"),
        ({"identity_key": 5}, "base64"),
        ({"identity_key": "c2hvcnQ="}, "at least 32 bytes"),
        ({"identity_key": "@@@@"}, "base64"),
        ({"identity_key": KEY, "email": {"smtp_host": "h"}}, "from"),
        ({"identity_key": KEY, "mail": EMAIL}, "unknown options"),
    ],
)
def test_bad_options(raw: dict[str, Any], message: str) -> None:
    with pytest.raises(ValueError, match=message) as raised:
        parse_config(raw)
    assert KEY not in str(raised.value)
