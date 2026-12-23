# SPDX-License-Identifier: AGPL-3.0-only
"""Independent checks of WP1's test vectors (contracts/testvectors/server-release/).

tools/testvectors/wp1/release_ref.py reads a manifest as JSON and checks signatures with
libsodium. The reader here is the other kind that contracts/formats/server-release.md allows
for: it knows no JSON, cuts the signature off the end of the line and finds the fields by
their names, as install.sh does with the tools of a fresh machine, and it checks signatures
with OpenSSL (`cryptography`).
"""

import base64
import json
import re
from pathlib import Path
from typing import Any

import pytest
from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

ROOT = Path(__file__).resolve().parents[2]
CHECKED_FILES = ["server-release/manifest.json"]
DATA = json.loads((ROOT / "contracts" / "testvectors" / CHECKED_FILES[0]).read_text(encoding="utf-8"))
READ = {case["id"]: case for case in DATA["read"]}
KEY = r"[A-Za-z0-9_-]{43}"
SIG = r"[A-Za-z0-9_-]{86}"
CHANGE = re.compile(
    rf'(\{{"ctx":"usir:server-release-keys:v1","keys":\["({KEY})","({KEY})"\]),"sig":"({SIG})"\}}'
)
FIELDS = {
    "archive_sha256": '"([0-9a-f]{64})"',
    "archive_size": "([1-9][0-9]*)",
    "commit": '"([0-9a-f]{40})"',
    "date": '"(20[0-9]{2}-[0-9]{2}-[0-9]{2})"',
    "install_sha256": '"([0-9a-f]{64})"',
    "release": "([1-9][0-9]*)",
    "security": "(0|[1-9][0-9]*)",
}


def decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def signed_by_one_of(keys: list[str], body: str, sig: str) -> bool:
    for key in keys:
        try:
            Ed25519PublicKey.from_public_bytes(decode(key)).verify(decode(sig), body.encode())
        except InvalidSignature:
            continue
        return True
    return False


def read_line(text: str, trusted: list[str]) -> dict[str, Any] | None:
    """The fields that install.sh needs, or None for a file that it refuses."""
    line = re.fullmatch(rf'(\{{.*),"sig":"({SIG})"\}}\n', text)
    if line is None or ',"ctx":"usir:server-release:v1",' not in line[1]:
        return None
    keys = trusted
    for change in CHANGE.finditer(line[1]):
        if signed_by_one_of(keys, change[1] + "}", change[4]):
            keys = [change[2], change[3]]
    if not signed_by_one_of(keys, line[1] + "}", line[2]):
        return None
    found = {name: re.findall(f'[{{,]"{name}":{value}[,}}]', line[1] + "}") for name, value in FIELDS.items()}
    if any(len(values) != 1 for values in found.values()):
        return None
    return {name: values[0] for name, values in found.items()}


@pytest.mark.parametrize("name", READ)
def test_a_reader_without_json_agrees(name: str) -> None:
    case = READ[name]
    found = read_line(case["text"], case["trusted"])
    if "error" in case:
        assert found is None
    else:
        assert found == {field: str(case["manifest"][field]) for field in FIELDS}


def test_the_manifest_is_the_file_without_its_signature() -> None:
    for case in DATA["read"]:
        if "manifest" in case:
            signed = json.loads(case["text"])
            del signed["sig"]
            assert case["manifest"] == signed


def test_every_reason_and_both_results_are_there() -> None:
    assert {case.get("error") for case in DATA["read"]} == {
        None,
        "not_a_manifest",
        "wrong_ctx",
        "bad_signature",
        "bad_field",
    }


def test_signing() -> None:
    keys = {key["id"]: key for key in DATA["keys"]}
    for key in keys.values():
        public = Ed25519PrivateKey.from_private_bytes(decode(key["seed"])).public_key()
        assert public.public_bytes(Encoding.Raw, PublicFormat.Raw) == decode(key["public_key"])
    for case in DATA["sign"]:
        body = json.dumps(case["object"], ensure_ascii=False, separators=(",", ":"), sort_keys=True)
        private = Ed25519PrivateKey.from_private_bytes(decode(keys[case["key"]]["seed"]))
        sig = base64.urlsafe_b64encode(private.sign(body.encode())).rstrip(b"=").decode()
        if "text" in case:
            assert case["text"] == f'{body[:-1]},"sig":"{sig}"}}\n'
        else:
            assert case["signed"] == {**case["object"], "sig": sig}


def test_no_key_belongs_to_two_pairs() -> None:
    """The rule that keeps a replaced key from coming back."""
    public = [key["public_key"] for key in DATA["keys"]]
    assert len(set(public)) == len(public) == 8
