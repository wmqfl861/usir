# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.common.signing against contracts/testvectors/signing/."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from usir_synapse.common import signing

VECTORS = Path(__file__).resolve().parents[4] / "contracts" / "testvectors" / "signing"


def _load(name: str) -> dict[str, Any]:
    return json.loads((VECTORS / name).read_text(encoding="utf-8"))


ED25519 = _load("ed25519.json")
CANONICAL = _load("canonical-json.json")
KEYS = {key["id"]: key for key in ED25519["keys"]}


@pytest.mark.parametrize("case", CANONICAL["cases"], ids=lambda c: c["id"])
def test_canonical_json(case: dict[str, Any]) -> None:
    if "canonical" in case:
        value = signing.parse_json(case["input"])
        assert signing.canonical_json(value).decode("utf-8") == case["canonical"]
        assert signing.canonical_json(value).hex() == case["canonical_hex"]
    else:
        with pytest.raises(signing.SignatureError):
            signing.canonical_json(signing.parse_json(case["input"]))


@pytest.mark.parametrize("case", ED25519["sign"], ids=lambda c: c["id"])
def test_sign_matches_the_vectors(case: dict[str, Any]) -> None:
    seed = signing.b64url_decode(KEYS[case["key"]]["seed"])
    assert signing.signing_input(case["object"]).decode("utf-8") == case["signing_input"]
    assert signing.sign(case["object"], seed) == case["signed"]


def _verify_case(case: dict[str, Any]) -> None:
    key = signing.b64url_decode(case["public_key"])
    obj = case["object"] if "object" in case else signing.parse_json(case["input"])
    signing.verify(obj, case["expected_ctx"], key)


@pytest.mark.parametrize("case", ED25519["verify"], ids=lambda c: c["id"])
def test_verify(case: dict[str, Any]) -> None:
    if case["result"] == "valid":
        _verify_case(case)
    else:
        with pytest.raises(signing.SignatureError) as e:
            _verify_case(case)
        assert e.value.reason == case["result"]


def test_the_strict_rejections_are_covered() -> None:
    """signing.md: these three must be rejected by every verifier."""
    ids = {case["id"]: case["result"] for case in ED25519["verify"]}
    for case_id in ("non-canonical-s", "small-order-key", "small-order-r"):
        assert ids[case_id] != "valid"


def test_known_answers() -> None:
    import nacl.signing

    for case in ED25519["ed25519_known_answer"]:
        seed = signing.b64url_decode(KEYS[case["key"]]["seed"])
        message = bytes.fromhex(case["message_hex"])
        assert nacl.signing.SigningKey(seed).sign(message).signature.hex() == case["signature_hex"]
        assert signing.public_key_of(seed) == signing.b64url_decode(KEYS[case["key"]]["public_key"])


@pytest.mark.parametrize(
    "text",
    ["AAA=", "AA+A", "A", "AB", "A B", "AAA\n", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB"],
)
def test_b64url_is_strict(text: str) -> None:
    with pytest.raises(ValueError):
        signing.b64url_decode(text)


def test_public_keys_must_have_32_bytes() -> None:
    with pytest.raises(signing.SignatureError) as e:
        signing.decode_public_key(signing.b64url(b"\x00" * 31))
    assert e.value.reason == "bad_public_key"
    with pytest.raises(signing.SignatureError):
        signing.decode_public_key(42)
    assert signing.decode_public_key(signing.b64url(b"\x01" * 32)) == b"\x01" * 32


def test_rejects_what_cannot_be_canonical() -> None:
    for value, reason in (
        ({"ctx": "x", "n": 1.5}, "float_not_allowed"),
        ({"ctx": "x", "n": 2**53}, "integer_out_of_range"),
        ({"ctx": "x", "s": "\ud800"}, "invalid_unicode"),
        ({"ctx": "x", "o": object()}, "unsupported_type"),
        ({"n": 1}, "missing_ctx"),
        ([1], "not_an_object"),
    ):
        with pytest.raises(signing.SignatureError) as e:
            signing.signing_input(value)
        assert e.value.reason == reason
    with pytest.raises(signing.SignatureError) as e:
        signing.parse_json('{"a": 1, "a": 2}')
    assert e.value.reason == "duplicate_key"
    with pytest.raises(signing.SignatureError) as e:
        signing.parse_json("{nope")
    assert e.value.reason == "invalid_json"


def nested(depth: int) -> Any:
    """``depth`` levels: an object holding arrays, the outermost counting as 1."""
    value: Any = 0
    for _ in range(depth - 1):
        value = [value]
    return {"ctx": "x", "n": value} if depth > 1 else {"ctx": "x"}


def test_at_most_128_levels() -> None:
    """signing.md: objects and arrays nest at most 128 levels, the outermost one is 1."""
    assert signing.MAX_DEPTH == 128
    signing.check_limits(nested(128))
    signing.canonical_json(nested(128))
    for value in (nested(129), nested(200)):
        with pytest.raises(signing.SignatureError) as e:
            signing.check_limits(value)
        assert e.value.reason == "invalid_json"
    # Keys count at their object's level: an object at level 128 may still have keys.
    deepest: Any = {"k": 1}
    for _ in range(127):
        deepest = [deepest]
    signing.check_limits(deepest)
    with pytest.raises(signing.SignatureError):
        signing.check_limits([deepest])


def test_deep_text_is_no_json() -> None:
    """Text nested past what Python's parser can follow is invalid_json, not a
    RecursionError, and so is text deeper than 128 levels once checked."""
    for depth in (129, 5000, 100_000):
        text = "[" * depth + "]" * depth
        try:
            value = signing.parse_json(text)
        except signing.SignatureError as e:
            assert e.reason == "invalid_json"
            continue
        with pytest.raises(signing.SignatureError) as raised:
            signing.check_limits(value)
        assert raised.value.reason == "invalid_json"


def test_long_integers_are_out_of_range_before_python_converts_them() -> None:
    """Python refuses to convert more than 4300 digits with a bare ValueError; the
    parser answers integer_out_of_range first, and range checks the rest."""
    for text in ("9" * 5000, "-" + "9" * 5000, "1" + "0" * 16, "-" + "1" * 17):
        with pytest.raises(signing.SignatureError) as e:
            signing.parse_json(f'{{"a": {text}}}')
        assert e.value.reason == "integer_out_of_range", text
    assert signing.parse_json('{"a": -9007199254740991}') == {"a": -(2**53 - 1)}
    # Sixteen digits parse; past 2^53 − 1 the limits refuse them.
    value = signing.parse_json('{"a": 9999999999999999}')
    with pytest.raises(signing.SignatureError) as e:
        signing.check_limits(value)
    assert e.value.reason == "integer_out_of_range"
    # Fractions and exponents are no integers: the float rule decides.
    with pytest.raises(signing.SignatureError) as e:
        signing.check_limits(signing.parse_json('{"a": 1e400}'))
    assert e.value.reason == "float_not_allowed"
