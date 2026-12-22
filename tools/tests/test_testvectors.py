# SPDX-License-Identifier: AGPL-3.0-only
"""Checks the published test vectors with code that shares nothing with the generator.

tools/testvectors/ produces the vectors with PyNaCl (libsodium) and canonicaljson.
These tests recompute what they can with the standard library and `cryptography`
(OpenSSL), so a bug in the reference implementation does not go unnoticed just
because the vectors agree with it.

The files of work packages that define more formats are checked the same way in
their own test_testvectors_<wpN>.py next to this file, which lists them in
CHECKED_FILES.
"""

import base64
import hashlib
import importlib
import ipaddress
import json
import string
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


FIRST_BATCH = {
    "account-id/regular.json",
    "account-id/key.json",
    "oidc-nonce/nonce.json",
    "signing/canonical-json.json",
    "signing/ed25519.json",
    "errors/callback.json",
}


def _checked_by_work_packages() -> dict[str, str]:
    """Vector file -> the test_testvectors_<wpN>.py that checks it."""
    checked: dict[str, str] = {}
    for path in sorted(Path(__file__).parent.glob("test_testvectors_wp*.py")):
        for rel in importlib.import_module(path.stem).CHECKED_FILES:
            assert rel not in FIRST_BATCH and rel not in checked, f"{path.name}: {rel} is checked twice"
            checked[rel] = path.name
    return checked


def test_every_vector_file_is_checked() -> None:
    files = {p.relative_to(VECTORS).as_posix() for p in VECTORS.rglob("*.json")}
    assert files == FIRST_BATCH | set(_checked_by_work_packages())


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


def _is_server_name(text: str) -> bool:
    """A second reading of account-id.md: lower case, a DNS name or an IP literal (IPv6
    in brackets), perhaps a port."""
    if text != text.lower() or len(text) > 255:
        return False
    if text.startswith("["):
        host, _, rest = text[1:].partition("]")
        try:
            ipaddress.IPv6Address(host)
        except ValueError:
            return False
    else:
        host, colon, port = text.partition(":")
        rest = colon + port
        if not host or set(host) - set(string.ascii_lowercase + string.digits + ".-"):
            return False
    return rest == "" or (rest[0] == ":" and 1 <= len(rest[1:]) <= 5 and set(rest[1:]) <= set(string.digits))


def test_account_id_parse_results_follow_the_shape_rules() -> None:
    seen = set()
    for rel in ("account-id/regular.json", "account-id/key.json"):
        for case in _load(rel)["parse"]:
            head, _, server = case["input"].partition(":")
            kind, length = {"@u": ("regular", 16), "@k": ("key", 32)}.get(head[:2], ("", 0))
            id_part = head[2:]
            expected: dict[str, object]
            if len(id_part) != length or set(id_part) - set("abcdefghijklmnopqrstuvwxyz234567") or not server:
                expected = {"error": "not_a_usir_account_id"}
            elif not _is_server_name(server):
                expected = {"error": "invalid_server_name"}
            else:
                expected = {"result": {"kind": kind, "id_part": id_part, "server_name": server}}
            assert {k: v for k, v in case.items() if k not in ("id", "input")} == expected, case["id"]
            seen.add(expected.get("error", kind))
    assert seen == {"regular", "key", "not_a_usir_account_id", "invalid_server_name"}


def test_oidc_nonces() -> None:
    data = _load("oidc-nonce/nonce.json")
    refused = data["refused"]
    assert any(c["server_name"] != c["server_name"].lower() for c in refused)
    for case in refused:
        assert len(_unb64url(case["server_nonce"])) == 32, case["id"]
        assert not _is_server_name(case["server_name"]), case["id"]
        assert case["error"] == "invalid_server_name", case["id"]
    for case in data["cases"]:
        assert _is_server_name(case["server_name"]), case["id"]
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


def _levels(value: object) -> int:
    if isinstance(value, dict):
        return 1 + max(map(_levels, value.values()), default=0)
    if isinstance(value, list):
        return 1 + max(map(_levels, value), default=0)
    return 0


def test_the_nesting_cases_are_128_and_129_levels_of_both_kinds() -> None:
    cases = {c["id"]: c for c in _load("signing/canonical-json.json")["cases"]}
    for case_id, depth in (("depth-128", 128), ("depth-129", 129)):
        text = cases[case_id]["input"]
        assert _levels(json.loads(text)) == depth, case_id
        assert (text.count("{"), text.count("[")) == ((depth + 1) // 2, depth // 2), case_id
    assert "canonical" in cases["depth-128"]
    assert cases["depth-129"]["error"] == "invalid_json"


def test_the_huge_integer_is_longer_than_python_converts_by_default() -> None:
    case = next(c for c in _load("signing/canonical-json.json")["cases"] if c["id"] == "huge-integer")
    digits = case["input"].removeprefix('{"a":').removesuffix("}")
    assert digits.isdigit() and len(digits) > 4300
    assert case["error"] == "integer_out_of_range"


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
    case = next(c for c in ed25519["verify"] if c["id"] == "small-order-key")
    assert case["result"] == "bad_signature"
    assert _unb64url(case["public_key"]) == IDENTITY_POINT
    sig = _unb64url(case["object"]["sig"])
    assert sig[:32] == IDENTITY_POINT
    assert int.from_bytes(sig[32:], "little") == 0


# Edwards25519 in affine coordinates, only to tell small-order points apart: the
# verifier below must not trust OpenSSL for the check that OpenSSL does not make.
FIELD_P = 2**255 - 19
CURVE_D = -121665 * pow(121666, -1, FIELD_P) % FIELD_P
SQRT_MINUS_ONE = pow(2, (FIELD_P - 1) // 4, FIELD_P)


def _decode_point(encoded: bytes) -> tuple[int, int] | None:
    # Non-canonical y (>= p) is reduced, so that its point is judged like any other.
    y = (int.from_bytes(encoded, "little") & ((1 << 255) - 1)) % FIELD_P
    x2 = (y * y - 1) * pow(CURVE_D * y * y + 1, -1, FIELD_P) % FIELD_P
    x = pow(x2, (FIELD_P + 3) // 8, FIELD_P)
    if (x * x - x2) % FIELD_P:
        x = x * SQRT_MINUS_ONE % FIELD_P
    if (x * x - x2) % FIELD_P:
        return None
    if x & 1 != encoded[31] >> 7:
        x = (FIELD_P - x) % FIELD_P
    return x, y


def _add(p: tuple[int, int], q: tuple[int, int]) -> tuple[int, int]:
    (x1, y1), (x2, y2) = p, q
    t = CURVE_D * x1 * x2 * y1 * y2 % FIELD_P
    x3 = (x1 * y2 + y1 * x2) * pow(1 + t, -1, FIELD_P) % FIELD_P
    y3 = (y1 * y2 + x1 * x2) * pow(1 - t, -1, FIELD_P) % FIELD_P
    return x3, y3


def _is_small_order(encoded: bytes) -> bool:
    point = _decode_point(encoded)
    if point is None:
        return False  # not a point at all; the signature check itself fails
    for _ in range(3):
        point = _add(point, point)
    return point == (0, 1)


def _encode(point: tuple[int, int]) -> bytes:
    x, y = point
    return (y | (x & 1) << 255).to_bytes(32, "little")


def _multiply(point: tuple[int, int], n: int) -> tuple[int, int]:
    result = (0, 1)
    while n:
        if n & 1:
            result = _add(result, point)
        point = _add(point, point)
        n >>= 1
    return result


def test_the_small_order_check_finds_the_eight_torsion_points() -> None:
    # [L]Q lies in the 8-torsion for every curve point Q: find one of order 8, take its multiples.
    generator = None
    for y in range(2, 200):
        q = _decode_point(y.to_bytes(32, "little"))
        if q is not None and _multiply(t := _multiply(q, ED25519_ORDER), 4) != (0, 1):
            generator = t
            break
    assert generator is not None
    torsion = {_multiply(generator, i) for i in range(8)}
    assert len(torsion) == 8
    assert all(_is_small_order(_encode(point)) for point in torsion)
    assert _is_small_order((FIELD_P + 1).to_bytes(32, "little"))  # the identity, y written as p + 1
    assert _is_small_order(bytes(32))  # y = 0, order 4
    assert not _is_small_order(_unb64url("11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"))
    assert not _is_small_order(_encode(_add(q, generator)))  # a mixed-order point is not small


def _strict_openssl(public: bytes, sig: bytes, message: bytes) -> bool:
    """signing.md step 4 on top of OpenSSL: S < L, A and R not small-order, then verify."""
    if len(sig) != 64 or int.from_bytes(sig[32:], "little") >= ED25519_ORDER:
        return False
    if _is_small_order(public) or _is_small_order(sig[:32]):
        return False
    try:
        Ed25519PublicKey.from_public_bytes(public).verify(sig, message)
    except (InvalidSignature, ValueError):
        return False
    return True


def _signature_cases(ed25519: dict) -> list[tuple[dict, bytes, bytes, bytes]]:
    cases = []
    for case in ed25519["verify"]:
        if case["result"] not in ("valid", "bad_signature"):
            continue
        body = _received(case)
        sig = _unb64url(body.pop("sig"))
        cases.append((case, _unb64url(case["public_key"]), sig, _canonical(body).encode("utf-8")))
    return cases


def test_every_signature_case_with_openssl_and_the_small_order_precheck(ed25519: dict) -> None:
    cases = _signature_cases(ed25519)
    assert {c["id"] for c, *_ in cases} >= {
        "valid", "non-canonical-s", "small-order-key", "small-order-r",
        "mixed-order-key", "non-canonical-key", "non-canonical-r",
    }
    for case, public, sig, message in cases:
        assert _strict_openssl(public, sig, message) == (case["result"] == "valid"), case["id"]


@pytest.mark.parametrize("case_id", ["small-order-key", "small-order-r", "non-canonical-key"])
def test_openssl_alone_accepts_the_small_order_cases(ed25519: dict, case_id: str) -> None:
    # Why signing.md tells verifiers built on OpenSSL to reject small-order A and R first.
    case, public, sig, message = next(c for c in _signature_cases(ed25519) if c[0]["id"] == case_id)
    assert case["result"] == "bad_signature"
    Ed25519PublicKey.from_public_bytes(public).verify(sig, message)


def test_small_order_r_is_made_with_the_normal_key1(ed25519: dict) -> None:
    _case, public, sig, message = next(c for c in _signature_cases(ed25519) if c[0]["id"] == "small-order-r")
    assert sig[:32] == IDENTITY_POINT
    assert not _is_small_order(public)
    assert public == _unb64url(ed25519["keys"][0]["public_key"])
    # [S]B = R + [k]A with R the identity means S = k * a mod L for key1's scalar a.
    digest = hashlib.sha512(_unb64url(ed25519["keys"][0]["seed"])).digest()
    scalar = (int.from_bytes(digest[:32], "little") & ((1 << 254) - 8)) | (1 << 254)
    k = int.from_bytes(hashlib.sha512(sig[:32] + public + message).digest(), "little") % ED25519_ORDER
    assert int.from_bytes(sig[32:], "little") == k * scalar % ED25519_ORDER


BASE_POINT = _decode_point(bytes.fromhex("58" + "66" * 31))
NON_CANONICAL_IDENTITY = (FIELD_P + 1).to_bytes(32, "little")


def _challenge(sig: bytes, public: bytes, message: bytes) -> int:
    return int.from_bytes(hashlib.sha512(sig[:32] + public + message).digest(), "little") % ED25519_ORDER


def test_the_mixed_order_key_passes_only_with_the_cofactor(ed25519: dict) -> None:
    _case, public, sig, message = next(c for c in _signature_cases(ed25519) if c[0]["id"] == "mixed-order-key")
    x, y = _decode_point(_unb64url(ed25519["keys"][0]["public_key"]))
    point = _decode_point(public)
    torsion = _add(point, ((FIELD_P - x) % FIELD_P, y))  # the key minus key1's A
    assert _multiply(torsion, 4) != (0, 1) and _multiply(torsion, 8) == (0, 1)
    assert not _is_small_order(public)
    left = _multiply(BASE_POINT, int.from_bytes(sig[32:], "little"))
    right = _add(_decode_point(sig[:32]), _multiply(point, _challenge(sig, public, message)))
    assert left != right  # [S]B = R + [k]A fails ...
    assert _multiply(left, 8) == _multiply(right, 8)  # ... and holds multiplied by 8


def test_the_non_canonical_cases_write_the_identity_as_p_plus_1(ed25519: dict) -> None:
    cases = {c[0]["id"]: c for c in _signature_cases(ed25519)}
    # non-canonical-key: with A the identity, [S]B = R whatever the message.
    _case, public, sig, _message = cases["non-canonical-key"]
    assert public == NON_CANONICAL_IDENTITY and _decode_point(public) == (0, 1)
    assert not _is_small_order(sig[:32])
    assert _multiply(BASE_POINT, int.from_bytes(sig[32:], "little")) == _decode_point(sig[:32])
    # non-canonical-r: small-order-r's construction with R written as p + 1.
    _case, public, sig, message = cases["non-canonical-r"]
    assert sig[:32] == NON_CANONICAL_IDENTITY
    assert public == _unb64url(ed25519["keys"][0]["public_key"])
    digest = hashlib.sha512(_unb64url(ed25519["keys"][0]["seed"])).digest()
    scalar = (int.from_bytes(digest[:32], "little") & ((1 << 254) - 8)) | (1 << 254)
    assert int.from_bytes(sig[32:], "little") == _challenge(sig, public, message) * scalar % ED25519_ORDER


# ---------------------------------------------------------------------------
# errors/callback.json against the registry in contracts/errors/


def test_callback_error_vectors_match_the_registry() -> None:
    import gen_constants

    registry = {e.code: e for e in gen_constants.load_errors(VECTORS.parent / "errors")}
    data = _load("errors/callback.json")
    assert data["synapse"] == "1.167.0"
    callbacks = set()
    for case in data["cases"]:
        code, params = case["expect"]["errcode"], case["expect"]["params"]
        info = registry[code]
        assert info.via_callback and info.http == case["status"] == 403, case["id"]
        assert set(params) == set(info.params), case["id"]
        assert case["response"] == {"errcode": code, "error": case["response"]["error"], **params}
        assert isinstance(case["response"]["error"], str) and case["response"]["error"]
        if "returns" in case["module"]:
            standard, fields = case["module"]["returns"]
            assert standard == "M_FORBIDDEN" and fields == {"errcode": code, **params}, case["id"]
        else:
            raised = case["module"]["raises"]
            assert raised == {"http": 403, "errcode": code, "error": case["response"]["error"],
                              "additional_fields": params}, case["id"]
        callbacks.add(case["callback"])
    assert callbacks == {
        "user_may_create_room",
        "user_may_invite",
        "user_may_join_room",
        "check_event_for_spam",
        "check_event_allowed",
    }
