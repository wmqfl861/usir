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
    ]
    return vector_file(
        "signing/canonical-json",
        "contracts/formats/signing.md",
        "Canonical JSON as in Matrix, plus the restrictions of U社: no floats, integers "
        "within +/-(2^53-1), no duplicate keys, valid Unicode only.",
        cases=cases,
    )


def small_order_r_signature(seed: bytes, message: bytes) -> bytes:
    """A signature whose R is the identity point, with S = H(R || A || M) * a mod L.

    It satisfies [S]B = R + [k]A without the cofactor, so a verifier that does not reject
    a small-order R accepts it (OpenSSL); libsodium and ed25519-dalek's verify_strict do
    not. Only the holder of the private key can make one: no forgery, but it splits
    verifiers that the format requires to agree (contracts/formats/signing.md).
    """
    digest = hashlib.sha512(seed).digest()
    scalar = int.from_bytes(digest[:32], "little")
    scalar = (scalar & ((1 << 254) - 8)) | (1 << 254)  # RFC 8032 section 5.1.5 clamping
    public = ref.public_key(seed)
    k = int.from_bytes(hashlib.sha512(IDENTITY_POINT + public + message).digest(), "little") % ED25519_L
    return IDENTITY_POINT + (k * scalar % ED25519_L).to_bytes(32, "little")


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
    return vector_file(
        "oidc-nonce/nonce",
        "contracts/formats/oidc-nonce.md",
        "Nonce the app gives to Google or Apple: base64url(SHA-256('usir:oidc-nonce:v1' || "
        "server nonce (32 bytes) || server name (UTF-8))). The same server nonce gives a "
        "different nonce for every server name.",
        cases=cases,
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
