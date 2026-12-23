# SPDX-License-Identifier: AGPL-3.0-only
"""WP1's test vector file: contracts/testvectors/server-release/manifest.json.

generate.py picks up GENERATORS from here. The texts come from release_ref.py; the cases
are listed below. Every key and hash is a public test value, never to be used for anything
real.
"""

from __future__ import annotations

import hashlib
import json
from typing import Any

import usir_ref as ref
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from generate import vector_file
from wp1 import release_ref as rel

SPEC = "contracts/formats/server-release.md"


def test_bytes(label: str) -> bytes:
    return hashlib.sha256(f"usir test vector: server release {label}".encode()).digest()


#: Three pairs, each of a key for every day and a spare one, and the pair of a stranger.
SEEDS = {name: test_bytes(f"key {name}") for name in ("a1", "a2", "b1", "b2", "c1", "c2", "x1", "x2")}
PUBLIC = {name: ref.public_key(seed) for name, seed in SEEDS.items()}
PAIRS = {pair: [PUBLIC[f"{pair}1"], PUBLIC[f"{pair}2"]] for pair in "abcx"}

MANIFEST = {
    "archive_sha256": test_bytes("archive").hex(),
    "archive_size": 2912345,
    "commit": test_bytes("commit").hex()[:40],
    "ctx": rel.RELEASE_CTX,
    "date": "2027-01-10",
    "install_sha256": test_bytes("install.sh").hex(),
    "release": 7,
    "security": 5,
}
A_TO_B = rel.change_keys(PAIRS["b"], SEEDS["a2"])
B_TO_C = rel.change_keys(PAIRS["c"], SEEDS["b1"])


def without(name: str) -> dict[str, Any]:
    return {key: value for key, value in MANIFEST.items() if key != name}


def signed_by(name: str, *changes: dict[str, Any], **fields: Any) -> str:
    manifest = {**MANIFEST, **fields}
    if changes:
        manifest["next_keys"] = list(changes)
    return rel.write(manifest, SEEDS[name])


def swapped(text: str, old: str, new: str) -> str:
    if text.count(old) != 1:
        raise ValueError(f"{old!r} is not there once")
    return text.replace(old, new)


def dressed_up(signed: str, words: str) -> str:
    """A signed text with ``words`` between what the signature covers and the signature."""
    body, sig = signed.rstrip("\n").removesuffix('"}').rsplit(',"sig":"', 1)
    return f'{body},"sig":"{words}"sig":"{sig}"}}'


def manifest_as_a_change_of_keys() -> str:
    """What somebody with a public manifest and no key can make: the manifest stands in ``next_keys``
    and hands over to their own pair, which has signed the rest."""
    keys = ref.canonical_json({"ctx": rel.KEYS_CTX, "keys": [ref.b64url(key) for key in PAIRS["x"]]}).decode()
    change = dressed_up(signed_by("a1"), keys[1:-1])
    body = ref.canonical_json({**MANIFEST, "next_keys": ["CHANGE"], "release": 8}).decode()
    body = swapped(body, '"CHANGE"', change)
    sig = Ed25519PrivateKey.from_private_bytes(SEEDS["x1"]).sign(body.encode())
    return f'{body[:-1]},"sig":"{ref.b64url(sig)}"}}\n'


def change_of_keys_as_a_manifest() -> str:
    """The same with a public change of keys, which gets the fields of a manifest."""
    fields = ref.canonical_json({**MANIFEST, "release": 8}).decode()
    return dressed_up(ref.canonical_json(A_TO_B).decode(), fields[1:-1] + ", ") + "\n"


def sign_cases() -> list[dict[str, Any]]:
    """What signing gives, to the byte. The last one is an item of ``next_keys``."""
    cases = []
    for case_id, key, manifest in [
        ("manifest", "a1", MANIFEST),
        ("manifest-after-a-change-of-keys", "b1", {**MANIFEST, "next_keys": [A_TO_B]}),
    ]:
        cases.append({"id": case_id, "key": key, "object": manifest, "text": rel.write(manifest, SEEDS[key])})
    change = {name: value for name, value in A_TO_B.items() if name != "sig"}
    cases.append({"id": "change-of-keys", "key": "a2", "object": change, "signed": A_TO_B})
    return cases


def read_cases() -> list[dict[str, Any]]:
    once = signed_by("b1", A_TO_B)
    twice = signed_by("c2", A_TO_B, B_TO_C)
    plain = signed_by("a1")
    loose = json.dumps(json.loads(plain), separators=(", ", ": ")) + "\n"
    first = {"sig": json.loads(plain)["sig"], **MANIFEST}
    cases = [
        ("signed", "a", plain),
        ("signed-by-the-spare-key", "a", signed_by("a2")),
        ("first-release", "a", signed_by("a1", release=1, security=0)),
        # A reader that looks for names in the text must not find them inside a value.
        ("field-from-later", "a", signed_by("a1", note='第八版，"release":8,"security":8}')),
        ("keys-changed-once", "a", once),
        ("keys-changed-once/installed-since", "b", once),
        ("keys-changed-twice", "a", twice),
        ("keys-changed-twice/installed-between", "b", twice),
        ("keys-changed-twice/installed-since", "c", twice),
        ("other-key", "a", signed_by("x1")),
        ("changed-release", "a", swapped(plain, '"release":7', '"release":8')),
        ("changed-archive", "a", swapped(plain, MANIFEST["archive_sha256"], test_bytes("other").hex())),
        ("other-purpose", "a", signed_by("a1", ctx="usir:android-release:v1")),
        ("no-signature", "a", ref.canonical_json(MANIFEST).decode() + "\n"),
        # The key before a change no longer counts, also for those who still trust it.
        ("key-from-before-the-change", "a", signed_by("a1", A_TO_B)),
        ("key-from-before-the-change/installed-since", "b", signed_by("a1", A_TO_B)),
        # Whoever has a key that was replaced later leaves the later change out.
        ("later-change-left-out", "c", signed_by("b1", A_TO_B)),
        ("change-by-a-stranger", "a", signed_by("x1", rel.change_keys(PAIRS["x"], SEEDS["x2"]))),
        ("changes-in-the-wrong-order", "a", signed_by("c2", B_TO_C, A_TO_B)),
        (
            "change-for-another-purpose",
            "a",
            signed_by("b1", ref.sign({**A_TO_B, "ctx": "usir:release-key-rotation:v1"}, SEEDS["a2"])),
        ),
        # A reader that cuts the text must not find words that nobody has signed.
        ("manifest-as-a-change-of-keys", "a", manifest_as_a_change_of_keys()),
        ("change-of-keys-as-a-manifest", "a", change_of_keys_as_a_manifest()),
        ("spaces", "a", loose),
        ("signature-not-last", "a", json.dumps(first, separators=(",", ":")) + "\n"),
        ("field-behind-the-signature", "a", signed_by("a1", v=1)),
        ("second-line", "a", plain + plain),
        ("missing-field", "a", rel.write(without("archive_size"), SEEDS["a1"])),
        ("number-as-text", "a", signed_by("a1", release="7")),
    ]
    out = []
    for case_id, pair, text in cases:
        case: dict[str, Any] = {"id": case_id, "trusted": [ref.b64url(key) for key in PAIRS[pair]], "text": text}
        try:
            case["manifest"] = rel.read(text, PAIRS[pair])
        except rel.ManifestError as e:
            case["error"] = str(e)
        out.append(case)
    return out


def manifest() -> dict[str, Any]:
    return vector_file(
        "server-release/manifest",
        SPEC,
        "The signed manifest of a server release: what signing gives (sign), and what a reader "
        "who trusts two public keys makes of a file (read): the manifest without its signature, "
        "or a reason why it is refused. The keys are made up for these tests.",
        keys=[
            {"id": name, "seed": ref.b64url(SEEDS[name]), "public_key": ref.b64url(PUBLIC[name])}
            for name in SEEDS
        ],
        sign=sign_cases(),
        read=read_cases(),
    )


GENERATORS = {"server-release/manifest.json": manifest}
