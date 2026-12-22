# SPDX-License-Identifier: AGPL-3.0-only
"""Generate the first batch of test vectors in contracts/testvectors/.

    python3 tools/testvectors/generate.py          # rewrite the vector files
    python3 tools/testvectors/generate.py --check  # CI: fail if they differ

The cases are listed here; the expected outputs come from usir_ref.py. A vector
file must never be edited by hand: change the case list or the reference
implementation and regenerate, and treat any change of an existing expected
value as a breaking change of the format.

Work packages that define more formats add their files from their own package
next to this file, tools/testvectors/<wpN>/ (OWNERS.yaml gives it to them): its
generators.py has a GENERATORS mapping like the one below, and this script
picks it up. It may import helpers such as vector_file from this module. Their
independent checks are tools/tests/test_testvectors_<wpN>.py.
"""

from __future__ import annotations

import argparse
import difflib
import hashlib
import importlib
import json
import pathlib
import sys
from collections.abc import Callable
from typing import Any

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

import usir_ref as ref  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "contracts" / "testvectors"
HEADER = {
    "format": "usir-testvectors-v1",
    "generated_by": "tools/testvectors/generate.py",
    "license": "AGPL-3.0-only",
}

# RFC 8032 section 7.1, TEST 1 and TEST 2. Public test keys, never used for anything real.
RFC8032_TEST1_SEED = bytes.fromhex(
    "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"
)
RFC8032_TEST1_SIG_EMPTY = bytes.fromhex(
    "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
    "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
)
RFC8032_TEST2_SEED = bytes.fromhex(
    "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb"
)
ED25519_L = 2**252 + 27742317777372353535851937790883648493
IDENTITY_POINT = bytes([1]) + bytes(31)
SERVERS = ["hs1.usir.test", "hs2.usir.test", "usir.example"]


def vector_file(name: str, spec: str, description: str, **sections: Any) -> dict[str, Any]:
    return {**HEADER, "name": name, "spec": spec, "description": description, **sections}


# ---------------------------------------------------------------------------


def account_id_regular() -> dict[str, Any]:
    randoms = [
        bytes(10),
        bytes([0xFF] * 10),
        bytes.fromhex("0123456789abcdef0123"),
        hashlib.sha256(b"usir test vector: regular account id").digest()[:10],
    ]
    derive = []
    for i, r in enumerate(randoms):
        server = SERVERS[i % len(SERVERS)]
        localpart = ref.regular_localpart(r)
        derive.append(
            {
                "id": f"regular-{i + 1}",
                "random_hex": r.hex(),
                "server_name": server,
                "localpart": localpart,
                "user_id": ref.user_id(localpart, server),
            }
        )
    derive.append(
        {
            "id": "regular-port",
            "random_hex": randoms[2].hex(),
            "server_name": "hs1.usir.test:8448",
            "localpart": ref.regular_localpart(randoms[2]),
            "user_id": ref.user_id(ref.regular_localpart(randoms[2]), "hs1.usir.test:8448"),
        }
    )
    parse_inputs = [
        ("valid", derive[0]["user_id"]),
        ("valid-port", derive[-1]["user_id"]),
        ("uppercase", "@uAAAAAAAAAAAAAAAA:hs1.usir.test"),
        ("short", "@uaaaaaaaaaaaaaaa:hs1.usir.test"),
        ("long", "@uaaaaaaaaaaaaaaaaa:hs1.usir.test"),
        ("digit-outside-alphabet", "@uaaaaaaaaaaaaaaa1:hs1.usir.test"),
        ("no-server", "@uaaaaaaaaaaaaaaaa"),
        ("empty-server", "@uaaaaaaaaaaaaaaaa:"),
        ("bad-server", "@uaaaaaaaaaaaaaaaa:bad_server"),
        ("other-prefix", "@xaaaaaaaaaaaaaaaa:hs1.usir.test"),
        ("valid-ipv6", "@uaaaaaaaaaaaaaaaa:[2001:db8::1]:8448"),
        ("uppercase-server", "@uaaaaaaaaaaaaaaaa:HS1.usir.test"),
        ("uppercase-ipv6", "@uaaaaaaaaaaaaaaaa:[2001:DB8::1]:8448"),
        ("trailing-newline", "@uaaaaaaaaaaaaaaaa:hs1.usir.test\n"),
    ]
    return vector_file(
        "account-id/regular",
        "contracts/formats/account-id.md",
        "Regular account IDs: @u + lowercase base32 of 10 random bytes + : + server name.",
        derive=derive,
        parse=[parse_case(case_id, text) for case_id, text in parse_inputs],
    )


def parse_case(case_id: str, text: str) -> dict[str, Any]:
    try:
        return {"id": case_id, "input": text, "result": ref.parse_account_id(text)}
    except ValueError as e:
        return {"id": case_id, "input": text, "error": str(e)}


def account_id_key() -> dict[str, Any]:
    keys = [
        ("rfc8032-test1", ref.public_key(RFC8032_TEST1_SEED)),
        ("rfc8032-test2", ref.public_key(RFC8032_TEST2_SEED)),
        ("zero-bytes", bytes(32)),
    ]
    derive = []
    for case_id, key in keys:
        for server in SERVERS[:2]:
            localpart = ref.key_localpart(key)
            derive.append(
                {
                    "id": f"{case_id}@{server}",
                    "root_public_key": ref.b64url(key),
                    "preimage_hex": (ref.KEY_ID_LABEL + key).hex(),
                    "digest20_hex": ref.key_id_digest(key).hex(),
                    "localpart": localpart,
                    "server_name": server,
                    "user_id": ref.user_id(localpart, server),
                }
            )
    parse_inputs = [
        ("valid", derive[0]["user_id"]),
        ("short", "@k" + "a" * 31 + ":hs1.usir.test"),
        ("regular-length", "@k" + "a" * 16 + ":hs1.usir.test"),
        ("uppercase", "@K" + "a" * 32 + ":hs1.usir.test"),
        ("uppercase-server", "@k" + "a" * 32 + ":HS1.usir.test"),
        ("trailing-newline", "@k" + "a" * 32 + ":hs1.usir.test\n"),
    ]
    return vector_file(
        "account-id/key",
        "contracts/formats/account-id.md",
        "Key-identity account IDs: @k + lowercase base32 of the first 20 bytes of "
        "SHA-256('usir:key-id:v1' || root public key) + : + server name. The same root key "
        "gives the same 32 characters on every server.",
        derive=derive,
        parse=[parse_case(case_id, text) for case_id, text in parse_inputs],
    )


# ---------------------------------------------------------------------------


def canonical_case(case_id: str, text: str, note: str = "") -> dict[str, Any]:
    case: dict[str, Any] = {"id": case_id, "input": text}
    if note:
        case["note"] = note
    try:
        canonical = ref.canonical_json(ref.parse_json(text))
    except ref.CanonicalJsonError as e:
        case["error"] = str(e)
        return case
    case["canonical"] = canonical.decode("utf-8")
    case["canonical_hex"] = canonical.hex()
    return case


def signing_canonical() -> dict[str, Any]:
    cases = [
        canonical_case("sort-keys", '{"b":1,"a":2}'),
        canonical_case(
            "nested-and-whitespace",
            '{ "z": [3, 2, {"y": true, "x": null}],\n  "a": {"d": 1, "c": 2} }',
        ),
        canonical_case(
            "non-ascii-raw-utf8",
            '{"name":"\\u4e2d\\u6587","emoji":"\\ud83d\\ude00"}',
            "Non-ASCII characters are written as raw UTF-8, never as \\u escapes.",
        ),
        canonical_case(
            "key-order-code-points",
            '{"\\ud83d\\ude00":4,"\\ufb01":3,"\\u00e9":2,"a":1}',
            "Keys sort by Unicode code point. U+1F600 sorts after U+FB01; "
            "sorting by UTF-16 code units gets this wrong.",
        ),
        canonical_case(
            "escapes",
            '{"s":"\\u0000\\u001f\\u007f\\u2028\\"\\\\\\/"}',
            "Only quote, backslash and control characters below U+0020 are escaped; "
            "the solidus, U+007F and U+2028 are not.",
        ),
        canonical_case(
            "short-escapes",
            '{"s":"\\b\\f\\n\\r\\t"}',
            "Control characters with a two-character escape use it.",
        ),
        canonical_case(
            "integer-bounds",
            '{"min":-9007199254740991,"max":9007199254740991,"zero":0}',
        ),
        canonical_case("negative-zero", '{"a":-0}', "-0 is the integer 0."),
        canonical_case("empty", "{}"),
        canonical_case("float", '{"a":1.0}'),
        canonical_case("exponent", '{"a":1e2}', "Exponent notation is a float."),
        canonical_case("too-large", '{"a":9007199254740992}'),
        canonical_case("too-small", '{"a":-9007199254740992}'),
        canonical_case("nan", '{"a":NaN}'),
        canonical_case("duplicate-key", '{"a":1,"a":2}'),
        canonical_case("lone-surrogate", '{"a":"\\ud800"}'),
        canonical_case(
            "depth-128",
            nested_text(ref.MAX_DEPTH),
            "Objects and arrays may nest 128 levels deep, the outermost counting as level 1; "
            "the number inside does not count. Objects and arrays alternate, so a parser "
            "that counts only one of them lets depth-129 through.",
        ),
        canonical_case(
            "depth-129",
            nested_text(ref.MAX_DEPTH + 1),
            "One level deeper than signing.md allows: not JSON at all.",
        ),
        canonical_case(
            "huge-integer",
            '{"a":1' + "0" * 4999 + "}",
            "5000 digits, out of range like any integer beyond 2^53-1. Python refuses to "
            "convert more than 4300 digits by default; the answer is still this reason code.",
        ),
    ]
    return vector_file(
        "signing/canonical-json",
        "contracts/formats/signing.md",
        "Canonical JSON as in Matrix, plus the restrictions of U社: no floats, integers "
        "within +/-(2^53-1), no duplicate keys, valid Unicode only, at most 128 levels "
        "of objects and arrays.",
        cases=cases,
    )


def nested_text(levels: int) -> str:
    """JSON text of `levels` objects and arrays in turn, the outermost an object, around 0."""
    opening = "".join('{"a":' if level % 2 == 0 else "[" for level in range(levels))
    closing = "".join("}" if level % 2 == 0 else "]" for level in reversed(range(levels)))
    return opening + "0" + closing


# Edwards25519 in affine coordinates, only to build the signatures below that no
# Ed25519 library makes. The expected results still come from usir_ref (libsodium).
FIELD_P = 2**255 - 19
CURVE_D = -121665 * pow(121666, -1, FIELD_P) % FIELD_P
SQRT_MINUS_ONE = pow(2, (FIELD_P - 1) // 4, FIELD_P)
BASE_POINT = bytes.fromhex("5866666666666666666666666666666666666666666666666666666666666666")
# One of the four points of order 8.
ORDER_8_POINT = bytes.fromhex("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a")
# The identity point with y written as p + 1, not below p: a non-canonical encoding.
NON_CANONICAL_IDENTITY = (FIELD_P + 1).to_bytes(32, "little")

Point = tuple[int, int]


def decode_point(encoded: bytes) -> Point:
    y = int.from_bytes(encoded, "little") & ((1 << 255) - 1)
    assert y < FIELD_P, "only canonical encodings are decoded here"
    x2 = (y * y - 1) * pow(CURVE_D * y * y + 1, -1, FIELD_P) % FIELD_P
    x = pow(x2, (FIELD_P + 3) // 8, FIELD_P)
    if (x * x - x2) % FIELD_P:
        x = x * SQRT_MINUS_ONE % FIELD_P
    assert (x * x - x2) % FIELD_P == 0, "not a point on the curve"
    if x & 1 != encoded[31] >> 7:
        x = (FIELD_P - x) % FIELD_P
    return x, y


def encode_point(point: Point) -> bytes:
    x, y = point
    return (y | (x & 1) << 255).to_bytes(32, "little")


def add_points(p: Point, q: Point) -> Point:
    (x1, y1), (x2, y2) = p, q
    t = CURVE_D * x1 * x2 * y1 * y2 % FIELD_P
    return (
        (x1 * y2 + y1 * x2) * pow(1 + t, -1, FIELD_P) % FIELD_P,
        (y1 * y2 + x1 * x2) * pow(1 - t, -1, FIELD_P) % FIELD_P,
    )


def multiply_point(point: Point, n: int) -> Point:
    result = (0, 1)
    while n:
        if n & 1:
            result = add_points(result, point)
        point = add_points(point, point)
        n >>= 1
    return result


def secret_scalar(seed: bytes) -> tuple[int, bytes]:
    """The clamped scalar a of RFC 8032 section 5.1.5 and the prefix for the nonces."""
    digest = hashlib.sha512(seed).digest()
    scalar = int.from_bytes(digest[:32], "little")
    return (scalar & ((1 << 254) - 8)) | (1 << 254), digest[32:]


def challenge(r: bytes, public: bytes, message: bytes) -> int:
    """k = SHA-512(R || A || M) mod L, over the bytes as written."""
    return int.from_bytes(hashlib.sha512(r + public + message).digest(), "little") % ED25519_L


def small_order_r_signature(seed: bytes, message: bytes, r: bytes = IDENTITY_POINT) -> bytes:
    """A signature whose R is the identity point, with S = H(R || A || M) * a mod L.

    It satisfies [S]B = R + [k]A without the cofactor, so a verifier that does not reject
    a small-order R accepts it (OpenSSL); libsodium and ed25519-dalek's verify_strict do
    not. Only the holder of the private key can make one: no forgery, but it splits
    verifiers that the format requires to agree (contracts/formats/signing.md). `r` is
    the identity's encoding, canonical or not.
    """
    scalar, _prefix = secret_scalar(seed)
    k = challenge(r, ref.public_key(seed), message)
    return r + (k * scalar % ED25519_L).to_bytes(32, "little")


def mixed_order_key_signature(seed: bytes, message: bytes) -> tuple[bytes, bytes]:
    """The public key A + T, for the seed's A and a point T of order 8, and a signature
    made with the seed's scalar a for that key: R = [r]B, S = r + k * a mod L.

    Then [S]B = R + [k](A + T) - [k]T. The equation without the cofactor fails when k is
    not a multiple of 8, which the nonce is chosen for, while the one with the cofactor,
    [8][S]B = [8]R + [8][k](A + T), holds: only verifiers that multiply by 8 accept it.
    """
    scalar, prefix = secret_scalar(seed)
    base = decode_point(BASE_POINT)
    torsion = decode_point(ORDER_8_POINT)
    assert multiply_point(torsion, 4) != (0, 1) and multiply_point(torsion, 8) == (0, 1)
    public_point = add_points(multiply_point(base, scalar), torsion)
    public = encode_point(public_point)
    for counter in range(256):
        nonce = hashlib.sha512(prefix + message + bytes([counter])).digest()
        r = int.from_bytes(nonce, "little") % ED25519_L
        r_point = multiply_point(base, r)
        k = challenge(encode_point(r_point), public, message)
        if k % 8:
            break
    s = (r + k * scalar) % ED25519_L
    left, right = multiply_point(base, s), add_points(r_point, multiply_point(public_point, k))
    assert left != right and multiply_point(left, 8) == multiply_point(right, 8)
    return public, encode_point(r_point) + s.to_bytes(32, "little")


def identity_key_signature() -> bytes:
    """A signature that passes [S]B = R + [k]A for every message when A is the identity:
    R = [r]B and S = r, with r fixed. R is not small-order, only the key is."""
    r = int.from_bytes(hashlib.sha512(b"usir test vector: identity key").digest(), "little") % ED25519_L
    return encode_point(multiply_point(decode_point(BASE_POINT), r)) + r.to_bytes(32, "little")


def signing_ed25519() -> dict[str, Any]:
    seed1, seed2 = RFC8032_TEST1_SEED, RFC8032_TEST2_SEED
    pk1, pk2 = ref.public_key(seed1), ref.public_key(seed2)
    assert ref.b64url(RFC8032_TEST1_SIG_EMPTY) == ref.b64url(
        __import__("nacl.signing").signing.SigningKey(seed1).sign(b"").signature
    ), "Ed25519 implementation does not reproduce RFC 8032 TEST 1"

    keys = [
        {"id": "key1", "source": "RFC 8032 section 7.1 TEST 1", "seed": ref.b64url(seed1), "public_key": ref.b64url(pk1)},
        {"id": "key2", "source": "RFC 8032 section 7.1 TEST 2", "seed": ref.b64url(seed2), "public_key": ref.b64url(pk2)},
    ]
    objects = {
        "basic": {"ctx": "usir:test:v1", "n": 1, "text": "你好"},
        "nested": {"ctx": "usir:test:v1", "list": [3, 1, 2], "obj": {"b": True, "a": None}},
    }
    sign_cases = []
    signed: dict[str, dict[str, Any]] = {}
    for obj_id, obj in objects.items():
        for key_id, seed in (("key1", seed1), ("key2", seed2)):
            result = ref.sign(obj, seed)
            signed[f"{obj_id}/{key_id}"] = result
            sign_cases.append(
                {
                    "id": f"{obj_id}/{key_id}",
                    "key": key_id,
                    "object": obj,
                    "signing_input": ref.signing_input(obj).decode("utf-8"),
                    "signed": result,
                }
            )
    # Signing an object that already carries a sig field ignores and replaces it.
    stale = {**objects["basic"], "sig": "AAAA"}
    sign_cases.append(
        {
            "id": "basic/key1/replaces-existing-sig",
            "key": "key1",
            "object": stale,
            "signing_input": ref.signing_input(stale).decode("utf-8"),
            "signed": ref.sign(stale, seed1),
        }
    )

    good = signed["basic/key1"]
    sig = ref.b64url_decode(good["sig"])
    r, s = sig[:32], int.from_bytes(sig[32:], "little")
    non_canonical_s = r + (s + ED25519_L).to_bytes(32, "little")

    def verify_case(case_id: str, obj: Any, key: bytes, ctx: str = "usir:test:v1", note: str = "") -> dict[str, Any]:
        case = {"id": case_id, "expected_ctx": ctx, "public_key": ref.b64url(key)}
        if isinstance(obj, str):
            case["input"] = obj
            parsed = ref.parse_json(obj)
        else:
            case["object"] = obj
            parsed = obj
        if note:
            case["note"] = note
        case["result"] = ref.verify(parsed, ctx, key)
        return case

    mixed_key, mixed_sig = mixed_order_key_signature(seed1, ref.signing_input(good))
    standard_b64 = good["sig"].replace("-", "+").replace("_", "/")
    assert standard_b64 != good["sig"], "pick objects whose signature contains - or _"
    reordered = json.dumps(
        dict(reversed(list(good.items()))), ensure_ascii=True, indent=1
    )
    verify_cases = [
        verify_case("valid", good, pk1),
        verify_case("valid-reordered-text", reordered, pk1, note="Field order, whitespace and escapes in transit do not matter."),
        verify_case("valid-key2", signed["nested/key2"], pk2),
        verify_case("wrong-key", good, pk2),
        verify_case("wrong-ctx", good, pk1, ctx="usir:other:v1", note="A signature made for one purpose is never accepted for another."),
        verify_case("tampered-field", {**good, "n": 2}, pk1),
        verify_case("added-field", {**good, "extra": 1}, pk1),
        verify_case("missing-sig", {k: v for k, v in good.items() if k != "sig"}, pk1),
        verify_case("missing-ctx", {k: v for k, v in good.items() if k != "ctx"}, pk1),
        verify_case("sig-with-padding", {**good, "sig": good["sig"] + "=="}, pk1),
        verify_case("sig-standard-base64", {**good, "sig": standard_b64}, pk1,
                    note="The standard base64 alphabet (+ and /) is rejected."),
        verify_case("sig-truncated", {**good, "sig": good["sig"][:-2]}, pk1),
        verify_case("non-canonical-s", {**good, "sig": ref.b64url(non_canonical_s)}, pk1,
                    note="S + L must be rejected (strict verification)."),
        verify_case("small-order-key", {**good, "sig": ref.b64url(IDENTITY_POINT + bytes(32))}, IDENTITY_POINT,
                    note="Identity point as public key with R = identity and S = 0. Accepted by lax verifiers, "
                    "rejected by strict ones."),
        verify_case("small-order-r", {**good, "sig": ref.b64url(small_order_r_signature(seed1, ref.signing_input(good)))},
                    pk1, note="R is the identity point and S = H(R || A || M) * a mod L for the normal key1, so the "
                    "equation holds without the cofactor. Only the key holder can make it. Accepted by OpenSSL, "
                    "rejected by libsodium and ed25519-dalek's verify_strict."),
        verify_case("mixed-order-key", {**good, "sig": ref.b64url(mixed_sig)}, mixed_key,
                    note="The key is key1's A plus a point of order 8, the signature made with key1's scalar for "
                    "that key and k not a multiple of 8: [8][S]B = [8]R + [8][k]A holds, [S]B = R + [k]A does not. "
                    "Accepted by verifiers that multiply by the cofactor (ZIP 215), which signing.md does not."),
        verify_case("non-canonical-key", {**good, "sig": ref.b64url(identity_key_signature())},
                    NON_CANONICAL_IDENTITY,
                    note="The key is the identity point with y written as p + 1. With A the identity the equation "
                    "is [S]B = R for every message, met by R = [r]B, S = r. The key is judged by the point it "
                    "stands for: small order. Accepted by OpenSSL, and by verifiers that only know the canonical "
                    "encodings of the small-order points."),
        verify_case("non-canonical-r", {**good, "sig": ref.b64url(
                        small_order_r_signature(seed1, ref.signing_input(good), NON_CANONICAL_IDENTITY))},
                    pk1, note="As small-order-r with R written as y = p + 1, and k over those bytes. Accepted by "
                    "verifiers that decode R and compare points without the small-order check (ZIP 215)."),
        verify_case("float-field", '{"ctx":"usir:test:v1","f":1.5,"sig":"' + good["sig"] + '"}', pk1),
    ]
    return vector_file(
        "signing/ed25519",
        "contracts/formats/signing.md",
        "Signatures over JSON objects: Ed25519 over the canonical JSON of the object without "
        "its sig field. Every signed object carries a ctx field naming its purpose; verifiers "
        "check ctx against the purpose they expect before anything else.",
        keys=keys,
        ed25519_known_answer=[
            {"id": "rfc8032-test1-empty", "key": "key1", "message_hex": "",
             "signature_hex": RFC8032_TEST1_SIG_EMPTY.hex()}
        ],
        sign=sign_cases,
        verify=verify_cases,
    )


# ---------------------------------------------------------------------------


def oidc_nonce() -> dict[str, Any]:
    nonces = [
        ("zeros", bytes(32)),
        ("ones", bytes([0xFF] * 32)),
        ("counting", bytes(range(32))),
    ]
    cases = []
    for nonce_id, server_nonce in nonces:
        for server in SERVERS:
            preimage = ref.oidc_nonce_preimage(server_nonce, server)
            cases.append(
                {
                    "id": f"{nonce_id}@{server}",
                    "server_nonce": ref.b64url(server_nonce),
                    "server_name": server,
                    "preimage_hex": preimage.hex(),
                    "sha256_hex": hashlib.sha256(preimage).hexdigest(),
                    "nonce": ref.oidc_nonce(server_nonce, server),
                }
            )
    refused = []
    for case_id, server in [
        ("upper-case-server-name", "HS1.usir.test"),
        ("trailing-newline", "hs1.usir.test\n"),
        ("empty-server-name", ""),
        ("server-name-with-path", "hs1.usir.test/x"),
    ]:
        try:
            ref.oidc_nonce(bytes(32), server)
        except ValueError as e:
            refused.append(
                {"id": case_id, "server_nonce": ref.b64url(bytes(32)), "server_name": server, "error": str(e)}
            )
        else:
            raise AssertionError(f"{case_id} is not refused")
    return vector_file(
        "oidc-nonce/nonce",
        "contracts/formats/oidc-nonce.md",
        "Nonce the app gives to Google or Apple: base64url(SHA-256('usir:oidc-nonce:v1' || "
        "server nonce (32 bytes) || server name (UTF-8))). The same server nonce gives a "
        "different nonce for every server name. refused: server names that account-id.md "
        "does not allow, for which the app computes no nonce.",
        cases=cases,
        refused=refused,
    )


# ---------------------------------------------------------------------------
# Error responses of Synapse callbacks (contracts/errors/README.md)

# The "error" texts are what Synapse 1.167.0 itself puts there for the first four
# callbacks; for check_event_allowed the module chooses the message.
CALLBACK_CASES = [
    ("create-room", "user_may_create_room", "POST /_matrix/client/v3/createRoom",
     "return", "You are not permitted to create rooms", "USIR_DM_TEMPLATE_REQUIRED", {}),
    ("invite", "user_may_invite", "POST /_matrix/client/v3/rooms/{room_id}/invite",
     "return", "Invites have been disabled on this server", "USIR_DM_REQUEST_LIMIT_EXCEEDED",
     {"retry_in_ms": 21_600_000}),
    ("join", "user_may_join_room", "POST /_matrix/client/v3/join/{room_id}",
     "return", "Not allowed to join this room", "USIR_ROOM_NOT_ALLOWED", {}),
    ("send-message", "check_event_for_spam", "PUT /_matrix/client/v3/rooms/{room_id}/send/{type}/{txn_id}",
     "return", "This message has been rejected as probable spam", "USIR_DM_NUDGE_LIMIT_EXCEEDED",
     {"retry_in_ms": 3_600_000}),
    ("send-state", "check_event_allowed", "PUT /_matrix/client/v3/rooms/{room_id}/state/org.usir.community/",
     "raise", "rejected org.usir.community", "USIR_COMMUNITY_INVALID_STATE",
     {"event_type": "org.usir.community"}),
    ("send-state-no-params", "check_event_allowed",
     "PUT /_matrix/client/v3/rooms/{room_id}/state/org.usir.community.mute/",
     "raise", "rejected org.usir.community.mute", "USIR_COMMUNITY_INVALID_MUTE_TARGET", {}),
]


def errors_callback() -> dict[str, Any]:
    cases = []
    for case_id, callback, request, how, message, code, params in CALLBACK_CASES:
        if how == "return":
            # Synapse raises SynapseError(403, its own message, errcode=Codes.FORBIDDEN,
            # additional_fields=<the dict>), and the "errcode" in the dict wins.
            module = {"returns": ["M_FORBIDDEN", {"errcode": code, **params}]}
        else:
            module = {"raises": {"http": 403, "errcode": code, "error": message, "additional_fields": params}}
        cases.append(
            {
                "id": case_id,
                "callback": callback,
                "request": request,
                "module": module,
                "status": 403,
                "response": {"errcode": code, "error": message, **params},
                "expect": {"errcode": code, "params": params},
            }
        )
    return vector_file(
        "errors/callback",
        "contracts/errors/README.md",
        "What the client receives when a usir_synapse callback rejects a request with a USIR_ "
        "code: HTTP 403, the USIR_ code as errcode and the registered parameters as top-level "
        "fields. Server side: an integration test makes the pinned Synapse reject each case and "
        "asserts the status and every field except error. Core library: parsing each response "
        "with the ruma types that matrix-sdk uses must give expect.errcode and every parameter.",
        synapse="1.167.0",
        cases=cases,
    )


# The first batch; all_generators() adds the files of the work packages.
GENERATORS: dict[str, Callable[[], dict[str, Any]]] = {
    "account-id/regular.json": account_id_regular,
    "account-id/key.json": account_id_key,
    "signing/canonical-json.json": signing_canonical,
    "signing/ed25519.json": signing_ed25519,
    "oidc-nonce/nonce.json": oidc_nonce,
    "errors/callback.json": errors_callback,
}


def work_package_generators(base: pathlib.Path) -> dict[str, Callable[[], dict[str, Any]]]:
    """The GENERATORS of every tools/testvectors/<wpN>/generators.py, in name order."""
    found: dict[str, Callable[[], dict[str, Any]]] = {}
    for path in sorted(base.glob("wp*/generators.py")):
        module = importlib.import_module(f"{path.parent.name}.generators")
        for rel, make in module.GENERATORS.items():
            if rel in found:
                raise ValueError(f"{path}: {rel} is generated twice")
            found[rel] = make
    return found


def all_generators() -> dict[str, Callable[[], dict[str, Any]]]:
    """The first batch and the files of every work package.

    Collected when called, not on import: a generators.py that imports helpers
    from this module would otherwise run into a circular import when this file
    runs as a script.
    """
    found = dict(GENERATORS)
    for rel, make in work_package_generators(pathlib.Path(__file__).resolve().parent).items():
        if rel in found:
            raise ValueError(f"{rel} is generated twice")
        found[rel] = make
    return found


def render(data: dict[str, Any]) -> str:
    return json.dumps(data, ensure_ascii=False, indent=2) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="fail if the files differ")
    parser.add_argument("--out", type=pathlib.Path, default=OUT, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    failed = False
    generators = all_generators()
    for rel, make in generators.items():
        path = args.out / rel
        text = render(make())
        current = path.read_text(encoding="utf-8") if path.exists() else ""
        if args.check:
            if current != text:
                failed = True
                print(f"{path.relative_to(ROOT) if path.is_relative_to(ROOT) else path}: out of date")
                sys.stdout.writelines(
                    list(difflib.unified_diff(current.splitlines(True), text.splitlines(True), "committed", "generated"))[:40]
                )
        elif current != text:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
            print(f"wrote {path.relative_to(ROOT) if path.is_relative_to(ROOT) else path}")
    if args.check and not failed:
        print(f"test vectors are up to date ({len(generators)} files)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
