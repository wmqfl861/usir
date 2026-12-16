# SPDX-License-Identifier: AGPL-3.0-only
"""Checks the published test vectors with code that shares nothing with the generator.

tools/testvectors/ produces the vectors with PyNaCl (libsodium) and canonicaljson.
These tests recompute what they can with the standard library and `cryptography`
(OpenSSL), so a bug in the reference implementation does not go unnoticed just
because the vectors agree with it.
"""

import base64
import hashlib
import json
from pathlib import Path

import pytest
from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

VECTORS = Path(__file__).resolve().parents[2] / "contracts" / "testvectors"


def _load(rel: str) -> dict:
    data = json.loads((VECTORS / rel).read_text(encoding="utf-8"))
    assert data["format"] == "usir-testvectors-v1"
    return data


def _b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def _unb64url(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def _base32_lower(data: bytes) -> str:
    return base64.b32encode(data).rstrip(b"=").decode("ascii").lower()


def _canonical(value: object) -> str:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True)


def test_every_vector_file_is_checked_here() -> None:
    files = {p.relative_to(VECTORS).as_posix() for p in VECTORS.rglob("*.json")}
    assert files == {
        "account-id/regular.json",
        "account-id/key.json",
        "oidc-nonce/nonce.json",
        "signing/canonical-json.json",
        "signing/ed25519.json",
    }


def test_regular_account_ids() -> None:
    data = _load("account-id/regular.json")
    for case in data["derive"]:
        random = bytes.fromhex(case["random_hex"])
        assert len(random) == 10
        localpart = "u" + _base32_lower(random)
        assert case["localpart"] == localpart, case["id"]
        assert case["user_id"] == f"@{localpart}:{case['server_name']}", case["id"]


def test_key_account_ids() -> None:
    data = _load("account-id/key.json")
    for case in data["derive"]:
        key = _unb64url(case["root_public_key"])
        assert len(key) == 32
        preimage = b"usir:key-id:v1" + key
        assert case["preimage_hex"] == preimage.hex(), case["id"]
        digest = hashlib.sha256(preimage).digest()[:20]
        assert case["digest20_hex"] == digest.hex(), case["id"]
        localpart = "k" + _base32_lower(digest)
        assert case["localpart"] == localpart, case["id"]
        assert case["user_id"] == f"@{localpart}:{case['server_name']}", case["id"]


def test_account_id_parse_results_follow_the_shape_rules() -> None:
    for rel in ("account-id/regular.json", "account-id/key.json"):
        for case in _load(rel)["parse"]:
            if "error" in case:
                continue
            result = case["result"]
            localpart, _, server = case["input"][1:].partition(":")
            assert case["input"].startswith("@")
            assert result["server_name"] == server
            assert result["kind"] == {"u": "regular", "k": "key"}[localpart[0]]
            assert result["id_part"] == localpart[1:]
            assert len(localpart[1:]) == {"regular": 16, "key": 32}[result["kind"]]


def test_oidc_nonces() -> None:
    for case in _load("oidc-nonce/nonce.json")["cases"]:
        server_nonce = _unb64url(case["server_nonce"])
        assert len(server_nonce) == 32
        preimage = b"usir:oidc-nonce:v1" + server_nonce + case["server_name"].encode("utf-8")
        assert case["preimage_hex"] == preimage.hex(), case["id"]
        digest = hashlib.sha256(preimage).digest()
        assert case["sha256_hex"] == digest.hex(), case["id"]
        assert case["nonce"] == _b64url(digest), case["id"]


def test_canonical_json_of_the_accepted_inputs() -> None:
    cases = _load("signing/canonical-json.json")["cases"]
    accepted = [c for c in cases if "canonical" in c]
    assert accepted and len(accepted) < len(cases)  # both kinds are covered
    for case in accepted:
        expected = _canonical(json.loads(case["input"]))
        assert case["canonical"] == expected, case["id"]
        assert case["canonical_hex"] == expected.encode("utf-8").hex(), case["id"]


@pytest.fixture(scope="module")
def ed25519() -> dict:
    return _load("signing/ed25519.json")


def _keys(data: dict) -> dict[str, Ed25519PrivateKey]:
    keys = {}
    for key in data["keys"]:
        private = Ed25519PrivateKey.from_private_bytes(_unb64url(key["seed"]))
        public = private.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
        assert key["public_key"] == _b64url(public), key["id"]
        keys[key["id"]] = private
    return keys


def test_ed25519_known_answers(ed25519: dict) -> None:
    keys = _keys(ed25519)
    for case in ed25519["ed25519_known_answer"]:
        signature = keys[case["key"]].sign(bytes.fromhex(case["message_hex"]))
        assert case["signature_hex"] == signature.hex(), case["id"]


def test_signatures_are_ed25519_over_the_canonical_json_without_sig(ed25519: dict) -> None:
    keys = _keys(ed25519)
    for case in ed25519["sign"]:
        # A sig already present in the object is replaced, never signed over.
        unsigned = {k: v for k, v in case["object"].items() if k != "sig"}
        signing_input = _canonical(unsigned)
        assert case["signing_input"] == signing_input, case["id"]
        signed = dict(case["signed"])
        sig = signed.pop("sig")
        assert signed == unsigned, case["id"]
        # Ed25519 is deterministic: the same key and input give the same signature.
        expected = keys[case["key"]].sign(signing_input.encode("utf-8"))
        assert sig == _b64url(expected), case["id"]


def _received(case: dict) -> dict:
    # Some cases give the object as received text, to show that its layout does not matter.
    return dict(case["object"]) if "object" in case else json.loads(case["input"])


def test_valid_verify_cases_pass_with_openssl(ed25519: dict) -> None:
    valid = [c for c in ed25519["verify"] if c["result"] == "valid"]
    assert len(valid) >= 2
    for case in valid:
        body = _received(case)
        sig = _unb64url(body.pop("sig"))
        assert body["ctx"] == case["expected_ctx"], case["id"]
        public = Ed25519PublicKey.from_public_bytes(_unb64url(case["public_key"]))
        public.verify(sig, _canonical(body).encode("utf-8"))


@pytest.mark.parametrize("case_id", ["wrong-key", "tampered-field", "added-field"])
def test_bad_signatures_fail_with_openssl(ed25519: dict, case_id: str) -> None:
    case = next(c for c in ed25519["verify"] if c["id"] == case_id)
    assert case["result"] == "bad_signature"
    body = _received(case)
    sig = _unb64url(body.pop("sig"))
    public = Ed25519PublicKey.from_public_bytes(_unb64url(case["public_key"]))
    with pytest.raises(InvalidSignature):
        public.verify(sig, _canonical(body).encode("utf-8"))


ED25519_ORDER = 2**252 + 27742317777372353535851937790883648493
IDENTITY_POINT = bytes([1]) + bytes(31)


def test_non_canonical_s_is_a_valid_signature_plus_the_group_order(ed25519: dict) -> None:
    case = next(c for c in ed25519["verify"] if c["id"] == "non-canonical-s")
    body = _received(case)
    sig = _unb64url(body.pop("sig"))
    s = int.from_bytes(sig[32:], "little")
    assert s >= ED25519_ORDER
    reduced = sig[:32] + (s - ED25519_ORDER).to_bytes(32, "little")
    public = Ed25519PublicKey.from_public_bytes(_unb64url(case["public_key"]))
    public.verify(reduced, _canonical(body).encode("utf-8"))  # the same signature with S < L


def test_small_order_key_uses_the_identity_point(ed25519: dict) -> None:
    # OpenSSL's Ed25519, and with it `cryptography`, accepts this case: a verifier built on
    # it has to reject small-order public keys itself (contracts/formats/signing.md).
    case = next(c for c in ed25519["verify"] if c["id"] == "small-order-key")
    assert case["result"] == "bad_signature"
    assert _unb64url(case["public_key"]) == IDENTITY_POINT
    sig = _unb64url(case["object"]["sig"])
    assert sig[:32] == IDENTITY_POINT
    assert int.from_bytes(sig[32:], "little") == 0
