# SPDX-License-Identifier: AGPL-3.0-only
"""Independent checks of WP9's test vectors (contracts/testvectors/android-release/).

tools/testvectors/wp9/release_ref.py parses strictly and checks signatures with libsodium. The
reader here uses nothing of it: Python's own JSON, OpenSSL (`cryptography`) for the signatures
and the schema of the contract for the fields.
"""

import base64
import json
from pathlib import Path
from typing import Any

import pytest
from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import (
    Ed25519PrivateKey,
    Ed25519PublicKey,
)
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat
from jsonschema import Draft202012Validator
from referencing import Registry, Resource

CONTRACTS = Path(__file__).resolve().parents[2] / "contracts"
CHECKED_FILES = ["android-release/list.json"]
DATA = json.loads((CONTRACTS / "testvectors" / CHECKED_FILES[0]).read_text(encoding="utf-8"))
READ = {case["id"]: case for case in DATA["read"]}
KEYS = {key["id"]: key for key in DATA["keys"]}
#: What the schema lets pass and the text of the format does not.
BEYOND_THE_SCHEMA = {
    "version-name-blank",
    "minimum-beyond-the-version",
    "address-with-a-login",
    "address-with-a-fragment",
    "address-without-a-host",
    "notes-blank",
    "another-language-blank",
}


def schema() -> Draft202012Validator:
    files = [
        CONTRACTS / "formats" / "android-release.schema.json",
        CONTRACTS / "events" / "defs.schema.json",
    ]
    docs = {path.as_uri(): json.loads(path.read_text(encoding="utf-8")) for path in files}
    registry: Registry = Registry().with_resources(
        (uri, Resource.from_contents(doc)) for uri, doc in docs.items()
    )
    return Draft202012Validator({"$ref": files[0].as_uri()}, registry=registry)


SCHEMA = schema()


def decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def canonical(value: object) -> bytes:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode()


def signed_by(key: str, signed: dict[str, Any], ctx: str) -> bool:
    body = {name: value for name, value in signed.items() if name != "sig"}
    if body.get("ctx") != ctx or "sig" not in signed:
        return False
    try:
        Ed25519PublicKey.from_public_bytes(decode(key)).verify(decode(signed["sig"]), canonical(body))
    except InvalidSignature:
        return False
    return True


def read_again(text: str, trusted: str) -> str | None:
    """The key that has signed the list, or None for a text that the app refuses."""
    try:
        signed = json.loads(text)
    except ValueError:
        return None
    if not SCHEMA.is_valid(signed):
        return None
    for change in signed.get("next_keys", []):
        if signed_by(trusted, change, "usir:release-key-rotation:v1"):
            trusted = change["public_key"]
    return trusted if signed_by(trusted, signed, "usir:android-release:v1") else None


@pytest.mark.parametrize("name", READ)
def test_another_reader_agrees(name: str) -> None:
    case = READ[name]
    if name == "fraction":
        # 73400320.0 is an integer to JSON Schema, and signed text never has one.
        assert case["error"] == "not_a_list"
    elif name == "name-twice":
        assert case["error"] == "not_a_list" and case["text"].count('"size"') == 2
    elif name in BEYOND_THE_SCHEMA:
        assert case["error"] == "bad_field"
        assert read_again(case["text"], case["trusted"]) is not None
    else:
        assert read_again(case["text"], case["trusted"]) == case.get("key")


def test_the_release_is_the_text_without_its_signature() -> None:
    for case in DATA["read"]:
        assert ("release" in case) == ("key" in case) == ("error" not in case)
        if "release" in case:
            signed = json.loads(case["text"])
            del signed["sig"]
            assert case["release"] == signed


def test_every_reason_is_there() -> None:
    reasons = {None, "not_a_list", "wrong_ctx", "bad_signature", "bad_field"}
    assert {case.get("error") for case in DATA["read"]} == reasons


def test_signing() -> None:
    for key in KEYS.values():
        public = Ed25519PrivateKey.from_private_bytes(decode(key["seed"])).public_key()
        assert public.public_bytes(Encoding.Raw, PublicFormat.Raw) == decode(key["public_key"])
    for case in DATA["sign"]:
        private = Ed25519PrivateKey.from_private_bytes(decode(KEYS[case["key"]]["seed"]))
        sig = base64.urlsafe_b64encode(private.sign(canonical(case["object"]))).rstrip(b"=").decode()
        signed = {**case["object"], "sig": sig}
        if "text" in case:
            assert case["text"].encode() == canonical(signed)
        else:
            assert case["signed"] == signed
