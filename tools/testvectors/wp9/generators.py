# SPDX-License-Identifier: AGPL-3.0-only
"""WP9's test vector file: contracts/testvectors/android-release/list.json.

generate.py picks up GENERATORS from here. The texts come from release_ref.py; the cases are
listed below. Every key and hash is a public test value, never to be used for anything real.
"""

from __future__ import annotations

import hashlib
import json
from typing import Any

import usir_ref as ref
from generate import vector_file

from wp9 import release_ref as rel

SPEC = "contracts/formats/android-release.md"


def test_bytes(label: str) -> bytes:
    return hashlib.sha256(f"usir test vector: android release {label}".encode()).digest()


#: Three keys of the project, one after the other, and that of a stranger.
SEEDS = {name: test_bytes(f"key {name}") for name in "abcx"}
PUBLIC = {name: ref.public_key(seed) for name, seed in SEEDS.items()}

RELEASE = {
    "v": 1,
    "ctx": rel.RELEASE_CTX,
    "version_code": 12,
    "version_name": "1.2.0",
    "url": "https://usir.example/android/usir-1.2.0.apk",
    "sha256": test_bytes("package").hex(),
    "size": 73400320,
    "min_version_code": 3,
    "notes": {
        "zh-Hans": "修好了几个问题\n表情更多了",
        "en": "Several fixes\nMore emoji",
    },
    "ts": 1799150400000,
}
A_TO_B = rel.change_key(PUBLIC["b"], SEEDS["a"], 1800000000000)
B_TO_C = rel.change_key(PUBLIC["c"], SEEDS["b"], 1810000000000)


def without(name: str, fields: dict[str, Any] = RELEASE) -> dict[str, Any]:
    return {key: value for key, value in fields.items() if key != name}


def signed_by(name: str, *changes: Any, **fields: Any) -> str:
    release = {**RELEASE, **fields}
    if changes:
        release["next_keys"] = list(changes)
    return rel.write(release, SEEDS[name])


def swapped(text: str, old: str, new: str) -> str:
    if text.count(old) != 1:
        raise ValueError(f"{old!r} is not there once")
    return text.replace(old, new)


def sign_cases() -> list[dict[str, Any]]:
    """What signing gives, to the byte. The last one is an item of ``next_keys``."""
    cases = []
    for case_id, key, release in [
        ("list", "a", RELEASE),
        ("list-after-a-change-of-key", "b", {**RELEASE, "next_keys": [A_TO_B]}),
    ]:
        cases.append(
            {
                "id": case_id,
                "key": key,
                "object": release,
                "text": rel.write(release, SEEDS[key]),
            }
        )
    cases.append(
        {
            "id": "change-of-key",
            "key": "a",
            "object": without("sig", A_TO_B),
            "signed": A_TO_B,
        }
    )
    return cases


def read_cases() -> list[dict[str, Any]]:
    plain = signed_by("a")
    once = signed_by("b", A_TO_B)
    twice = signed_by("c", A_TO_B, B_TO_C)
    own_notes = RELEASE["notes"]
    cases = [
        ("signed", "a", plain),
        (
            "spaces",
            "a",
            json.dumps(json.loads(plain), ensure_ascii=False, indent=2) + "\n",
        ),
        ("field-from-later", "a", signed_by("a", channel="stable")),
        ("minimum-android", "a", signed_by("a", min_sdk=29)),
        ("later-version", "a", signed_by("a", v=2, channel="stable")),
        (
            "another-language",
            "a",
            signed_by("a", notes={**own_notes, "ja": "いくつかの修正"}),
        ),
        (
            "package-elsewhere",
            "a",
            signed_by("a", url="https://files.example.net/u/usir.apk?v=12"),
        ),
        # A change of the key, by whom it is read: a phone that has not asked for long, one that
        # knows the first new key already, and one that knows them all.
        ("key-changed-once", "a", once),
        ("key-changed-once/known", "b", once),
        (
            "key-changed-once/later-version",
            "a",
            signed_by("b", ref.sign({**A_TO_B, "v": 2, "why": "lost"}, SEEDS["a"])),
        ),
        ("key-changed-twice", "a", twice),
        ("key-changed-twice/one-known", "b", twice),
        ("key-changed-twice/both-known", "c", twice),
        # An item that the key of the moment has not signed is passed over, whoever signed it.
        (
            "item-by-a-stranger",
            "a",
            signed_by("a", rel.change_key(PUBLIC["x"], SEEDS["x"], 1)),
        ),
        (
            "item-by-a-stranger/between-two",
            "a",
            signed_by("c", A_TO_B, rel.change_key(PUBLIC["x"], SEEDS["x"], 1), B_TO_C),
        ),
        ("other-key", "a", signed_by("x")),
        (
            "changed-version",
            "a",
            swapped(plain, '"version_code":12', '"version_code":13'),
        ),
        (
            "changed-package",
            "a",
            swapped(plain, RELEASE["sha256"], test_bytes("other").hex()),
        ),
        ("changed-notes", "a", swapped(plain, "Several fixes", "Several faults")),
        ("no-signature", "a", ref.canonical_json(RELEASE).decode()),
        ("other-purpose", "a", signed_by("a", ctx="usir:server-release:v1")),
        ("no-purpose", "a", swapped(plain, '"ctx":"usir:android-release:v1",', "")),
        # The key before a change does not count any more, also for those who still trust it.
        ("key-from-before-the-change", "a", signed_by("a", A_TO_B)),
        ("key-from-before-the-change/change-known", "b", signed_by("a", A_TO_B)),
        ("key-from-before-the-change/change-left-out", "b", plain),
        ("key-between-two-changes", "a", signed_by("b", A_TO_B, B_TO_C)),
        (
            "list-by-a-stranger-with-his-own-change",
            "a",
            signed_by("x", rel.change_key(PUBLIC["x"], SEEDS["x"], 1)),
        ),
        ("changes-in-the-wrong-order", "a", signed_by("c", B_TO_C, A_TO_B)),
        (
            "change-for-another-purpose",
            "a",
            signed_by("b", ref.sign({**A_TO_B, "ctx": "usir:key-rotation:v1"}, SEEDS["a"])),
        ),
        (
            "change-with-another-key-in-it",
            "a",
            signed_by("x", {**A_TO_B, "public_key": ref.b64url(PUBLIC["x"])}),
        ),
        # What is no list at all.
        ("no-json", "a", "<!doctype html><title>404</title>"),
        ("no-object", "a", "[]"),
        (
            "name-twice",
            "a",
            swapped(plain, '"size":73400320', '"size":73400320,"size":73400320'),
        ),
        ("fraction", "a", swapped(plain, '"size":73400320', '"size":73400320.0')),
        ("next-keys-empty", "a", rel.write({**RELEASE, "next_keys": []}, SEEDS["a"])),
        (
            "next-keys-too-many",
            "a",
            signed_by("a", *[rel.change_key(PUBLIC["x"], SEEDS["x"], n) for n in range(17)]),
        ),
        ("next-keys-no-list", "a", signed_by("a", next_keys=A_TO_B)),
        ("next-keys-no-object", "a", signed_by("a", "b")),
        (
            "next-keys-without-a-version",
            "a",
            signed_by("b", ref.sign(without("v", A_TO_B), SEEDS["a"])),
        ),
        (
            "next-keys-short-key",
            "a",
            signed_by("a", ref.sign({**A_TO_B, "public_key": "AAAA"}, SEEDS["a"])),
        ),
        # Signed by the right key, and still not what the format says.
        ("version-missing", "a", rel.write(without("v"), SEEDS["a"])),
        ("version-code-as-text", "a", signed_by("a", version_code="12")),
        ("version-code-zero", "a", signed_by("a", version_code=0, min_version_code=0)),
        ("version-name-blank", "a", signed_by("a", version_name=" ")),
        ("version-name-too-long", "a", signed_by("a", version_name="1" * 65)),
        ("minimum-beyond-the-version", "a", signed_by("a", min_version_code=13)),
        (
            "address-without-tls",
            "a",
            signed_by("a", url="http://usir.example/android/usir-1.2.0.apk"),
        ),
        (
            "address-with-a-login",
            "a",
            signed_by("a", url="https://usir.example@files.example.net/usir.apk"),
        ),
        (
            "address-with-a-fragment",
            "a",
            signed_by("a", url="https://usir.example/android/usir-1.2.0.apk#now"),
        ),
        ("address-without-a-host", "a", signed_by("a", url="https:///usir.apk")),
        ("hash-in-capitals", "a", signed_by("a", sha256=RELEASE["sha256"].upper())),
        ("size-zero", "a", signed_by("a", size=0)),
        ("minimum-android-zero", "a", signed_by("a", min_sdk=0)),
        ("minimum-android-as-text", "a", signed_by("a", min_sdk="29")),
        ("notes-only-in-chinese", "a", signed_by("a", notes=without("en", own_notes))),
        ("notes-blank", "a", signed_by("a", notes={**own_notes, "en": "\n"})),
        ("notes-too-long", "a", signed_by("a", notes={**own_notes, "en": "x" * 4001})),
        ("another-language-blank", "a", signed_by("a", notes={**own_notes, "ja": " "})),
        ("time-missing", "a", rel.write(without("ts"), SEEDS["a"])),
    ]
    out = []
    for case_id, key, text in cases:
        case: dict[str, Any] = {
            "id": case_id,
            "trusted": ref.b64url(PUBLIC[key]),
            "text": text,
        }
        try:
            signer, release = rel.read(text, PUBLIC[key])
        except rel.ListError as e:
            case["error"] = str(e)
        else:
            case["key"] = ref.b64url(signer)
            case["release"] = release
        out.append(case)
    return out


def android_list() -> dict[str, Any]:
    return vector_file(
        "android-release/list",
        SPEC,
        "The signed list of Android versions: what signing gives (sign), and what the app makes "
        "of a text when it trusts one public key (read): the key that it trusts from then on and "
        "the list without its signature, or a reason why the text is refused. The keys are made "
        "up for these tests.",
        keys=[{"id": n, "seed": ref.b64url(SEEDS[n]), "public_key": ref.b64url(PUBLIC[n])} for n in SEEDS],
        sign=sign_cases(),
        read=read_cases(),
    )


GENERATORS = {"android-release/list.json": android_list}
