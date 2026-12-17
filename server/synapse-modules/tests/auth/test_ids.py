# SPDX-License-Identifier: AGPL-3.0-only
"""Account IDs against contracts/testvectors/account-id/, and device IDs."""

from __future__ import annotations

import re
from typing import Any

import pytest

from tests.auth.harness import load_vectors
from usir_synapse.auth import ids
from usir_synapse.common.signing import b64url_decode

REGULAR = load_vectors("account-id/regular.json")
KEY = load_vectors("account-id/key.json")


@pytest.mark.parametrize("case", REGULAR["derive"], ids=lambda c: c["id"])
def test_regular_ids_match_the_vectors(case: dict[str, Any]) -> None:
    localpart = ids.regular_localpart(bytes.fromhex(case["random_hex"]))
    assert localpart == case["localpart"]
    assert f"@{localpart}:{case['server_name']}" == case["user_id"]


@pytest.mark.parametrize("case", KEY["derive"], ids=lambda c: c["id"])
def test_key_ids_match_the_vectors(case: dict[str, Any]) -> None:
    localpart = ids.key_localpart(b64url_decode(case["root_public_key"]))
    assert localpart == case["localpart"]
    assert f"@{localpart}:{case['server_name']}" == case["user_id"]
    assert ids.is_key_localpart(localpart)


def test_random_ids_have_the_right_shape() -> None:
    regular = {ids.regular_localpart() for _ in range(50)}
    assert len(regular) == 50
    assert all(ids.REGULAR_LOCALPART_RE.fullmatch(r) for r in regular)
    devices = {ids.new_device_id() for _ in range(50)}
    assert len(devices) == 50
    assert all(re.fullmatch(r"[A-Z2-7]{16}", d) for d in devices)


def test_wrong_lengths_are_refused() -> None:
    with pytest.raises(ValueError):
        ids.regular_localpart(b"\x00" * 9)
    with pytest.raises(ValueError):
        ids.key_localpart(b"\x00" * 31)
    assert not ids.is_key_localpart("u" + "a" * 16)


def test_a_trailing_newline_is_not_part_of_an_id() -> None:
    key = ids.key_localpart(b"\x00" * 32)
    regular = ids.regular_localpart()
    assert ids.is_key_localpart(key) and ids.REGULAR_LOCALPART_RE.fullmatch(regular)
    assert not ids.is_key_localpart(key + "\n")
    assert not ids.REGULAR_LOCALPART_RE.fullmatch(regular + "\n")
    assert not ids.DEVICE_ID_RE.fullmatch(ids.new_device_id() + "\n")
