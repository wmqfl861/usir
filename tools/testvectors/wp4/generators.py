# SPDX-License-Identifier: AGPL-3.0-only
"""WP4's test vector files: contracts/testvectors/identity/, links/, sealed/, backup/ and
migration/.

generate.py picks up GENERATORS from here. The expected outputs come from identity_ref.py,
storage_ref.py, links_ref.py, sealed_ref.py, backup_ref.py and migration_ref.py; the cases
are listed below, those of backup/ in backup_vectors.py and those of migration/ in
migration_vectors.py. All seeds, keys and addresses are public test values, never to be used
for anything real.
"""

from __future__ import annotations

import base64
import copy
import hashlib
import json
from typing import Any

import usir_ref as ref
from generate import vector_file
from wp4 import backup_vectors
from wp4 import identity_ref as idref
from wp4 import links_ref as lref
from wp4 import migration_vectors
from wp4 import sealed_ref as sref
from wp4 import storage_ref as stref

SPEC = "contracts/formats/identity.md"
T0 = 1797465600000  # 2026-12-17T00:00:00Z
DAY = 86_400_000
SERVER = "hs1.usir.test"
OTHER_SERVER = "hs2.usir.test"


def test_seed(label: str) -> bytes:
    return hashlib.sha256(f"usir test vector: {label}".encode()).digest()[: idref.SEED_BYTES]


def wordlist_section() -> list[dict[str, str]]:
    return [
        {"language": lang, "file": idref.WORDLISTS[lang], "sha256": idref.WORDLIST_SHA256[lang]}
        for lang in ("english", "chinese_simplified")
    ]


# ---------------------------------------------------------------------------
# identity/mnemonic.json

MNEMONIC_SEEDS = [
    ("zero", bytes(16)),
    ("7f", bytes([0x7F] * 16)),
    ("80", bytes([0x80] * 16)),
    ("ff", bytes([0xFF] * 16)),
    ("counting", bytes(range(16))),
    ("hashed", test_seed("mnemonic")),
]


def _parse_case(case_id: str, text: str, note: str | None = None) -> dict[str, Any]:
    case: dict[str, Any] = {"id": case_id, "input": text}
    if note:
        case["note"] = note
    try:
        language, seed = idref.parse_mnemonic(text)
    except idref.MnemonicError as e:
        case["error"] = str(e)
    else:
        case["language"] = language
        case["seed_hex"] = seed.hex()
    return case


def identity_mnemonic() -> dict[str, Any]:
    encode = [
        {
            "id": case_id,
            "seed_hex": seed.hex(),
            "english": idref.mnemonic_text(seed, "english"),
            "chinese_simplified": idref.mnemonic_text(seed, "chinese_simplified"),
        }
        for case_id, seed in MNEMONIC_SEEDS
    ]
    seed = bytes([0x7F] * 16)
    en = idref.seed_to_mnemonic(seed, "english")
    zh = idref.seed_to_mnemonic(seed, "chinese_simplified")
    fullwidth = "\u3000".join("".join(chr(ord(c) - 0x61 + 0xFF41) for c in w) for w in en)
    unknown_zh = ["龘", *zh[1:]]
    parse = [
        _parse_case("english", " ".join(en)),
        _parse_case(
            "english-case-and-spacing",
            "  " + " ".join(w.upper() if i % 2 else w.capitalize() for i, w in enumerate(en[:6]))
            + "\t " + "\n".join(en[6:]) + " \n",
            "ASCII letters are lowercased; any White_Space separates words.",
        ),
        _parse_case("english-no-break-space", "\u00a0".join(en), "NFKC turns U+00A0 into a space."),
        _parse_case(
            "english-fullwidth",
            fullwidth,
            "Full-width letters and U+3000, as a Chinese input method types them; NFKC maps them to ASCII.",
        ),
        _parse_case("chinese", " ".join(zh)),
        _parse_case("chinese-no-spaces", "".join(zh), "A token with non-ASCII characters is split into characters."),
        _parse_case("chinese-ideographic-space", "\u3000".join(zh)),
        _parse_case("chinese-grouped", "".join(zh[:2]) + " " + "".join(zh[2:5]) + "  " + "".join(zh[5:])),
        _parse_case("eleven-words", " ".join(en[:11])),
        _parse_case("thirteen-words", " ".join([*en, "abandon"])),
        _parse_case("empty", ""),
        _parse_case("only-spaces", " \u3000 "),
        _parse_case("unknown-word", " ".join(["bitcoin", *en[1:]]), "Not a word of the English list."),
        _parse_case("prefix-only", " ".join(["lega", *en[1:]]), "Words are matched whole, never by prefix."),
        _parse_case("chinese-unknown-word", " ".join(unknown_zh)),
        _parse_case(
            "mixed-languages",
            " ".join([*en[:11], zh[11]]),
            "The first word picks the list; a word of the other list is unknown.",
        ),
        _parse_case("bad-checksum", " ".join(["abandon"] * 12)),
        _parse_case("chinese-bad-checksum", " ".join([zh[0]] * 12)),
        _parse_case("bad-checksum-last-word", " ".join([*en[:11], "zoo"])),
        _parse_case(
            "english-invisible-characters",
            "\ufeff" + " ".join(w[:2] + "\u00ad" + w[2:] if i == 3 else w for i, w in enumerate(en)) + "\u200e",
            "A byte order mark, a soft hyphen inside a word and a direction mark, as pasted text may carry; "
            "they are dropped.",
        ),
        _parse_case(
            "english-zero-width-space",
            "\u200b".join(en),
            "U+200B separates words like a space.",
        ),
        _parse_case(
            "chinese-bidi-and-joiners",
            "\u202b" + "\u200d".join(zh) + "\u202c",
            "Direction embedding and zero width joiners are dropped.",
        ),
        _parse_case(
            "english-word-joiner-inside",
            " ".join(w[:2] + "\u2060" + w[2:] if i == 0 else w for i, w in enumerate(en)),
            "U+2060 inside a word is dropped, so the word reads whole.",
        ),
        _parse_case(
            "english-every-invisible-character",
            " ".join(
                w[:1] + "".join(ch for j, ch in enumerate(sorted(idref.INVISIBLE)) if j % len(en) == i) + w[1:]
                for i, w in enumerate(en)
            ),
            "Every character that step 1 drops, each inside a word.",
        ),
    ]
    return vector_file(
        "identity/mnemonic",
        SPEC,
        "A 16-byte seed as a BIP-39 mnemonic of 12 words, in English and in Simplified Chinese, "
        "and how a typed mnemonic is read back.",
        wordlists=wordlist_section(),
        encode=encode,
        parse=parse,
    )


# ---------------------------------------------------------------------------
# identity/derive.json


def identity_derive() -> dict[str, Any]:
    derive = []
    for case_id, seed in MNEMONIC_SEEDS:
        private_key = idref.identity_signing_seed(seed)
        public_key = idref.identity_public_key(seed)
        derive.append(
            {
                "id": case_id,
                "seed_hex": seed.hex(),
                "english": idref.mnemonic_text(seed, "english"),
                "prk_hex": idref.hkdf_sha256_extract(seed).hex(),
                "identity_private_key_hex": private_key.hex(),
                "identity_public_key": ref.b64url(public_key),
                "user_id": ref.user_id(ref.key_localpart(public_key), SERVER),
                "recovery_hex": idref.hkdf_sha256(seed, idref.RECOVERY_LABEL).hex(),
                "recovery_passphrase": idref.recovery_passphrase(seed),
            }
        )
    return vector_file(
        "identity/derive",
        SPEC,
        "HKDF-SHA256 from the 16-byte seed, empty salt, the label as info, 32 bytes: the identity key's "
        "Ed25519 private key (usir:identity:v1) and the secret storage passphrase (usir:recovery:v1, "
        "base64url). user_id is the key identity's account ID on hs1.usir.test.",
        labels={"identity": idref.IDENTITY_LABEL.decode(), "recovery": idref.RECOVERY_LABEL.decode()},
        derive=derive,
    )


# ---------------------------------------------------------------------------
# identity/declarations.json


class Key:
    def __init__(self, name: str) -> None:
        self.name = name
        self.seed = test_seed(name)
        self.private = idref.identity_signing_seed(self.seed)
        self.public = idref.identity_public_key(self.seed)
        self.b64 = ref.b64url(self.public)

    def section(self) -> dict[str, str]:
        return {
            "id": self.name,
            "seed_hex": self.seed.hex(),
            "english": idref.mnemonic_text(self.seed, "english"),
            "public_key": self.b64,
        }


ROOT = Key("alice root")
SECOND = Key("alice second")
THIRD = Key("alice third")
MALLORY = Key("mallory")
BOB = Key("bob")


class MasterKey:
    """A Matrix cross-signing master key: a random Ed25519 private key, here the SHA-256 of
    its name. `secret` is how Matrix secret storage holds it (m.cross_signing.master):
    the private key in standard base64 without padding."""

    def __init__(self, name: str) -> None:
        self.name = name
        self.private = hashlib.sha256(f"usir test vector: {name}".encode()).digest()
        self.public = ref.public_key(self.private)
        self.b64 = ref.b64url(self.public)

    def section(self) -> dict[str, str]:
        return {
            "id": self.name,
            "secret": base64.b64encode(self.private).decode().rstrip("="),
            "public_key": self.b64,
        }


# The accounts' Matrix cross-signing master keys.
MASTER = MasterKey("alice cross-signing master")
OTHER_MASTER = MasterKey("other cross-signing master")
MASTER_KEY = MASTER.public
OTHER_MASTER_KEY = OTHER_MASTER.public


def _resign(obj: dict[str, Any], key: Key, master: MasterKey = MASTER, **changes: Any) -> dict[str, Any]:
    """A copy with fields changed and signed again; a declaration also by the master key,
    unless master_sig is one of the changes."""
    changed = copy.deepcopy(obj)
    changed.update(changes)
    if isinstance(obj, dict) and idref.MASTER_SIG_FIELD in obj and idref.MASTER_SIG_FIELD not in changes:
        changed = idref.sign_master(changed, master.private)
    return ref.sign(changed, key.private)


def _changed(obj: dict[str, Any], **changes: Any) -> dict[str, Any]:
    """A copy with fields changed and the old signature kept."""
    changed = copy.deepcopy(obj)
    changed.update(changes)
    return changed


def _without(obj: dict[str, Any], field: str, key: Key) -> dict[str, Any]:
    changed = {k: v for k, v in copy.deepcopy(obj).items() if k != field}
    if idref.MASTER_SIG_FIELD in changed:
        changed = idref.sign_master(changed, MASTER.private)
    return ref.sign(changed, key.private)


def _flip_sig(sig: str) -> str:
    return ("B" if sig[0] == "A" else "A") + sig[1:]


def _standard_base64(sig: str) -> str:
    standard = sig.replace("-", "+").replace("_", "/")
    return standard if standard != sig else "+" + sig[1:]


def _user(key: Key, server: str = SERVER) -> str:
    return ref.user_id(ref.key_localpart(key.public), server)


def _long_chain(n: int) -> tuple[list[dict[str, Any]], Key]:
    chain, prev = [], ROOT
    for i in range(n):
        nxt = Key(f"long chain {i + 1}")
        chain.append(idref.rotation_statement(prev.private, nxt.public, T0 + (i + 1) * DAY))
        prev = nxt
    return chain, prev


def _verify_case(case_id: str, decl: Any, expected: str, master: bytes, note: str | None) -> dict[str, Any]:
    case: dict[str, Any] = {"id": case_id}
    if note:
        case["note"] = note
    case.update(
        {
            "declaration": decl,
            "expected_user_id": expected,
            "actual_master_key": ref.b64url(master),
            "result": idref.verify_declaration(decl, expected, master),
        }
    )
    return case


def identity_declarations() -> dict[str, Any]:
    r1 = idref.rotation_statement(ROOT.private, SECOND.public, T0 + DAY)
    r2 = idref.rotation_statement(SECOND.private, THIRD.public, T0 + 2 * DAY)
    fork = idref.rotation_statement(ROOT.private, MALLORY.public, T0 + 3 * DAY)
    back = idref.rotation_statement(SECOND.private, ROOT.public, T0 + 2 * DAY)
    back_to_second = idref.rotation_statement(THIRD.private, SECOND.public, T0 + 3 * DAY)

    d0 = idref.declaration(ROOT.private, ROOT.public, [], SERVER, MASTER.private, T0)
    d1 = idref.declaration(SECOND.private, ROOT.public, [r1], SERVER, MASTER.private, T0 + DAY)
    d2 = idref.declaration(THIRD.private, ROOT.public, [r1, r2], SERVER, MASTER.private, T0 + 2 * DAY)
    d2_moved = idref.declaration(THIRD.private, ROOT.public, [r1, r2], OTHER_SERVER, MASTER.private, T0 + 3 * DAY)

    alice, alice2 = _user(ROOT), _user(ROOT, OTHER_SERVER)
    mallory_claims_alice = ref.sign(
        idref.sign_master(
            {
                "v": 1,
                "ctx": idref.DECLARATION_CTX,
                "root_key": MALLORY.b64,
                "current_key": MALLORY.b64,
                "chain": [],
                "user_id": alice,
                "cross_signing_master_key": OTHER_MASTER.b64,
                "ts": T0,
            },
            OTHER_MASTER.private,
        ),
        MALLORY.private,
    )
    # Mallory holds Alice's retired root key, not her master key's private key: a fork of
    # Alice's chain that binds her real master key, as in the review of #294 (important 1).
    forked_with_real_master = ref.sign(
        idref.sign_master(
            {
                "v": 1,
                "ctx": idref.DECLARATION_CTX,
                "root_key": ROOT.b64,
                "current_key": MALLORY.b64,
                "chain": [fork],
                "user_id": alice,
                "cross_signing_master_key": MASTER.b64,
                "ts": T0 + 3 * DAY,
            },
            MALLORY.private,
        ),
        MALLORY.private,
    )
    unsigned_d0 = {k: v for k, v in d0.items() if k not in ("sig", idref.MASTER_SIG_FIELD)}
    r1_by_new_key = ref.sign({k: v for k, v in r1.items() if k != "sig"}, SECOND.private)
    r1_other_ctx = ref.sign({**{k: v for k, v in r1.items() if k != "sig"}, "ctx": idref.LOGIN_CTX}, ROOT.private)

    # (id, declaration, expected user ID, actual master key, note)
    cases: list[tuple[str, Any, str, bytes, str | None]] = [
        ("root-only", d0, alice, MASTER_KEY, "Never rotated: current_key is root_key, chain is empty."),
        ("one-rotation", d1, alice, MASTER_KEY, None),
        ("two-rotations", d2, alice, MASTER_KEY, None),
        ("moved-server", d2_moved, alice2, MASTER_KEY, "The same chain under the account on another server."),
        ("not-an-object", [d0], alice, MASTER_KEY, None),
        ("wrong-ctx", _resign(d0, ROOT, ctx=idref.ROTATION_CTX), alice, MASTER_KEY, None),
        ("version-2", _resign(d0, ROOT, v=2), alice, MASTER_KEY, None),
        ("extra-field", _resign(d0, ROOT, note="hello"), alice, MASTER_KEY, "Unknown fields are rejected."),
        ("missing-field", _without(d0, "ts", ROOT), alice, MASTER_KEY, None),
        ("padded-key", _resign(d0, ROOT, root_key=ROOT.b64 + "="), alice, MASTER_KEY, None),
        ("regular-account-id", _resign(d0, ROOT, user_id="@uaaaaaaaaaaaaaaaa:" + SERVER), alice, MASTER_KEY, None),
        ("upper-case-server-name", _resign(d0, ROOT, user_id=f"@{ref.key_localpart(ROOT.public)}:HS1.usir.test"),
         alice, MASTER_KEY, "Server names are lower case (account-id.md): one server, one way to write it."),
        ("chain-item-extra-field", _resign(d1, SECOND, chain=[{**r1, "note": "x"}]), alice, MASTER_KEY, None),
        ("padded-sig", _changed(d0, sig=d0["sig"] + "=="), alice, MASTER_KEY, None),
        ("standard-base64-sig", _changed(d0, sig=_standard_base64(d0["sig"])), alice, MASTER_KEY,
         "The + and / of standard base64 instead of - and _."),
        ("other-account", d0, _user(BOB), MASTER_KEY, "Fetched from another account's profile."),
        ("other-server", d0, alice2, MASTER_KEY, "Fetched from the account of the same root key on another server."),
        ("claims-another-account", mallory_claims_alice, alice, MASTER_KEY,
         "Signed by its own key, but user_id is not the account that root_key gives."),
        ("chain-missing", _resign(d1, SECOND, chain=[]), alice, MASTER_KEY, None),
        ("chain-gap", _resign(d2, THIRD, chain=[r2]), alice, MASTER_KEY, "The first statement is not from root_key."),
        ("chain-out-of-order", _resign(d2, THIRD, chain=[r2, r1]), alice, MASTER_KEY, None),
        ("chain-ends-elsewhere", _resign(d2, SECOND, current_key=SECOND.b64), alice, MASTER_KEY,
         "The last new_key is not current_key."),
        ("chain-repeats-key", idref.declaration(ROOT.private, ROOT.public, [r1, back], SERVER, MASTER.private, T0),
         alice, MASTER_KEY, "Rotated back to the root key."),
        ("chain-tampered", _resign(d1, SECOND, chain=[_changed(r1, ts=r1["ts"] + 1)]), alice, MASTER_KEY, None),
        ("chain-signed-by-new-key", _resign(d1, SECOND, chain=[r1_by_new_key]), alice, MASTER_KEY,
         "A rotation statement must be signed by prev_key."),
        ("chain-other-ctx", _resign(d1, SECOND, chain=[r1_other_ctx]), alice, MASTER_KEY, None),
        ("signed-by-root-after-rotation", ref.sign({k: v for k, v in d1.items() if k != "sig"}, ROOT.private),
         alice, MASTER_KEY, "After a rotation only current_key signs."),
        ("master-key-mismatch", d0, alice, OTHER_MASTER_KEY, "The account uses another cross-signing master key."),
        ("bound-to-another-master-key", idref.declaration(ROOT.private, ROOT.public, [], SERVER, OTHER_MASTER.private, T0),
         alice, MASTER_KEY, "Signed by that master key too, but the account uses another one."),
        ("missing-master-sig", _without(d0, idref.MASTER_SIG_FIELD, ROOT), alice, MASTER_KEY, None),
        ("master-sig-not-string", _resign(d0, ROOT, master_sig=1), alice, MASTER_KEY, None),
        ("padded-master-sig", _resign(d0, ROOT, master_sig=d0[idref.MASTER_SIG_FIELD] + "=="), alice, MASTER_KEY, None),
        ("master-sig-by-current-key", ref.sign(idref.sign_master(unsigned_d0, ROOT.private), ROOT.private),
         alice, MASTER_KEY, "The identity key cannot stand in for the master key."),
        ("master-sig-of-another-declaration", _resign(d0, ROOT, master_sig=d1[idref.MASTER_SIG_FIELD]),
         alice, MASTER_KEY, "The master key signed d1, not this one."),
        ("master-sig-swapped", _changed(d0, master_sig=d1[idref.MASTER_SIG_FIELD]), alice, MASTER_KEY,
         "sig covers master_sig, so a swapped master_sig breaks sig first."),
        ("forked-with-the-real-master-key", forked_with_real_master, alice, MASTER_KEY,
         "A fork signed with a retired key, binding the account's real master key without its private key."),
        ("version-0", _resign(d0, ROOT, v=0), alice, MASTER_KEY, None),
        ("version-true", _resign(d0, ROOT, v=True), alice, MASTER_KEY, "true is not the integer 1."),
        ("version-string", _resign(d0, ROOT, v="2"), alice, MASTER_KEY, None),
        ("version-2-other-fields", ref.sign({"v": 2, "ctx": idref.DECLARATION_CTX, "later": "x"}, ROOT.private),
         alice, MASTER_KEY, "A later version may have other fields; the app asks the user to update."),
        ("ext-empty", _resign(d0, ROOT, ext={}), alice, MASTER_KEY, "The optional extension field."),
        ("ext-unknown-keys", _resign(d1, SECOND, ext={"later": {"nested": [1, "x"]}}), alice, MASTER_KEY,
         "Keys of ext that this version does not know are ignored."),
        ("ext-not-object", _resign(d0, ROOT, ext=[1]), alice, MASTER_KEY, None),
        ("ext-null", _resign(d0, ROOT, ext=None), alice, MASTER_KEY, None),
        ("ext-tampered", _changed(_resign(d0, ROOT, ext={"a": 1}), ext={"a": 2}), alice, MASTER_KEY,
         "ext is signed like every other field."),
        ("ext-added", _changed(d0, ext={}), alice, MASTER_KEY, "Adding ext breaks the signature."),
        ("chain-item-version-2", _resign(d1, SECOND, chain=[_resign(r1, ROOT, v=2)]), alice, MASTER_KEY,
         "A rotation statement of a later version inside the chain."),
        ("chain-item-not-object", _resign(d1, SECOND, chain=["x"]), alice, MASTER_KEY, None),
        ("chain-repeats-later-key", idref.declaration(SECOND.private, ROOT.public, [r1, r2, back_to_second],
                                                      SERVER, MASTER.private, T0 + 3 * DAY),
         alice, MASTER_KEY, "Rotated back to a key of the chain that is not the root key."),
        ("ts-zero", _resign(d0, ROOT, ts=0), alice, MASTER_KEY, None),
        ("ts-max", _resign(d0, ROOT, ts=idref.MAX_TS), alice, MASTER_KEY, None),
        ("ts-negative", _resign(d0, ROOT, ts=-1), alice, MASTER_KEY, None),
        ("ts-out-of-range", _changed(d0, ts=idref.MAX_TS + 1), alice, MASTER_KEY,
         "Outside the integers of canonical JSON, so malformed before any other check."),
        ("ts-string", _resign(d0, ROOT, ts=str(T0)), alice, MASTER_KEY, None),
        ("chain-ts-out-of-range", _changed(d1, chain=[_changed(r1, ts=idref.MAX_TS + 1)]), alice, MASTER_KEY, None),
    ]
    changes = {
        "v": 2,
        "ctx": idref.ROTATION_CTX,
        "root_key": MALLORY.b64,
        "current_key": THIRD.b64,
        "chain": [],
        "user_id": _user(ROOT, OTHER_SERVER),
        "cross_signing_master_key": ref.b64url(OTHER_MASTER_KEY),
        "ts": d1["ts"] + 1,
        "master_sig": _flip_sig(d1[idref.MASTER_SIG_FIELD]),
        "sig": _flip_sig(d1["sig"]),
    }
    for field, value in changes.items():
        expected = alice2 if field == "user_id" else alice
        cases.append((f"changed-{field.replace('_', '-')}", _changed(d1, **{field: value}), expected, MASTER_KEY,
                      f"one-rotation with {field} changed and the signature kept."))

    verify = [_verify_case(*case) for case in cases]

    # Declarations as JSON text, as a module or the app may read them.
    d0_text = json.dumps(d0)
    d1_text = json.dumps(d1)
    assert d1_text.count('"new_key": ') == 1
    def text_with(old: str, replacement: str) -> str:
        assert old in d0_text, old
        return d0_text.replace(old, replacement, 1)

    deep_ok = _resign(d0, ROOT, ext={"deep": _nested(idref.MAX_DEPTH - 2)})
    deep_too = _resign(d0, ROOT, ext={"deep": _nested(idref.MAX_DEPTH - 1)})
    text_cases: list[tuple[str, str, str | None]] = [
        ("valid-text", d0_text, "Whitespace between tokens is allowed in the text."),
        ("v-float", text_with('"v": 1', '"v": 1.0'), "1.0 is not an integer of canonical JSON."),
        ("ts-float", text_with(f'"ts": {T0}', f'"ts": {T0}.0'), None),
        ("ts-exponent", text_with(f'"ts": {T0}', '"ts": 1.7974656e12'), None),
        ("ts-nan", text_with(f'"ts": {T0}', '"ts": NaN'), None),
        ("ts-huge-integer", text_with(f'"ts": {T0}', '"ts": 1' + "0" * 4400),
         "Longer than some parsers read; out of range anyway."),
        ("duplicate-user-id", text_with('"user_id": ', f'"user_id": "{_user(BOB)}", "user_id": '),
         "A parser that keeps either value would see a valid or a mismatched declaration."),
        ("duplicate-in-ext", d0_text[:-1] + ', "ext": {"a": 1, "a": 1}}', None),
        ("lone-surrogate", d0_text[:-1] + ', "ext": {"a": "\\ud800"}}', None),
        ("lone-surrogate-keys", d0_text[:-1] + ', "ext": {"\\ud800": 1, "\\udc00": 2}}',
         "Two different lone surrogates: not a duplicate key, but invalid Unicode."),
        ("depth-128", json.dumps(deep_ok), "Objects and arrays nested 128 levels deep, the declaration being level 1."),
        ("depth-129", json.dumps(deep_too), None),
        ("not-json", d0_text[:-1], None),
        ("trailing-text", d0_text + " x", None),
        ("one-rotation-text", d1_text, "The one-rotation declaration as text."),
        ("duplicate-in-chain", d1_text.replace('"new_key": ', f'"new_key": "{MALLORY.b64}", "new_key": ', 1),
         "Inside a rotation statement of the chain: a parser that keeps the last value would see a valid "
         "declaration."),
    ]
    texts = []
    for case_id, text, note in text_cases:
        case = {"id": case_id}
        if note:
            case["note"] = note
        case.update(
            {
                "text": text,
                "expected_user_id": alice,
                "actual_master_key": ref.b64url(MASTER_KEY),
                "result": idref.verify_declaration_text(text, alice, MASTER_KEY),
            }
        )
        texts.append(case)

    rotation_cases: list[tuple[str, Any]] = [
        ("valid", r1),
        ("second", r2),
        ("wrong-ctx", r1_other_ctx),
        ("same-key", ref.sign({**{k: v for k, v in r1.items() if k != "sig"}, "new_key": ROOT.b64}, ROOT.private)),
        ("extra-field", _resign(r1, ROOT, note="x")),
        ("version-2", _resign(r1, ROOT, v=2)),
        ("tampered-new-key", _changed(r1, new_key=MALLORY.b64)),
        ("signed-by-new-key", r1_by_new_key),
        ("short-sig", _changed(r1, sig=r1["sig"][:-1])),
        ("not-an-object", [r1]),
        ("padded-prev-key", _resign(r1, ROOT, prev_key=ROOT.b64 + "=")),
        ("short-new-key", _resign(r1, ROOT, new_key=SECOND.b64[:-2])),
        ("ts-negative", _resign(r1, ROOT, ts=-1)),
        ("ts-out-of-range", _changed(r1, ts=idref.MAX_TS + 1)),
        ("version-0", _resign(r1, ROOT, v=0)),
    ]
    rotations = [
        {"id": case_id, "statement": statement, "result": idref.verify_rotation(statement)}
        for case_id, statement in rotation_cases
    ]

    def keys(*ks: Key) -> list[str]:
        return [k.b64 for k in ks]

    compare_cases: list[tuple[str, list[Key] | None, list[Key], str | None]] = [
        ("first-seen", None, [ROOT], None),
        ("same-root", [ROOT], [ROOT], None),
        ("same-rotated", [ROOT, SECOND], [ROOT, SECOND], None),
        ("extended", [ROOT], [ROOT, SECOND], "A rotation: the new chain becomes the known one."),
        ("extended-twice", [ROOT], [ROOT, SECOND, THIRD], None),
        ("shorter", [ROOT, SECOND, THIRD], [ROOT, SECOND], "A declaration from a key that was rotated away."),
        ("shorter-root-only", [ROOT, SECOND], [ROOT],
         "For example the rotated-away root key registered again on another server."),
        ("forked", [ROOT, SECOND], [ROOT, MALLORY], "Someone with the root key rotated it elsewhere."),
        ("forked-longer", [ROOT, SECOND], [ROOT, MALLORY, THIRD], None),
        ("forked-late", [ROOT, SECOND, THIRD], [ROOT, SECOND, MALLORY], None),
    ]
    chain_compare = []
    for case_id, known, seen, note in compare_cases:
        case = {"id": case_id}
        if note:
            case["note"] = note
        known_keys = [k.public for k in known] if known is not None else None
        case.update(
            {
                "known": keys(*known) if known is not None else None,
                "seen": keys(*seen),
                "result": idref.compare_chains(known_keys, [k.public for k in seen]),
            }
        )
        chain_compare.append(case)

    return vector_file(
        "identity/declarations",
        SPEC,
        "Identity declarations, key rotation statements and how a chain compares with the longest one "
        "known for its root ID. Keys derive from the listed seeds as in identity/derive.json. master_keys are "
        "the accounts' cross-signing master keys, which sign master_sig; secret is the private key as Matrix "
        "secret storage holds it (m.cross_signing.master, standard base64 without padding). texts holds "
        "declarations as JSON text, checked after a strict parse: a parse that fails, or a value outside "
        "the limits of canonical JSON, is malformed.",
        keys=[k.section() for k in (ROOT, SECOND, THIRD, MALLORY, BOB)],
        master_keys=[k.section() for k in (MASTER, OTHER_MASTER)],
        verify=verify,
        texts=texts,
        rotations=rotations,
        chain_compare=chain_compare,
    )


def _nested(levels: int) -> Any:
    """Arrays nested `levels` deep around an integer."""
    value: Any = 1
    for _ in range(levels):
        value = [value]
    return value


def identity_chain_limit() -> dict[str, Any]:
    chain64, last64 = _long_chain(idref.MAX_CHAIN)
    chain65, last65 = _long_chain(idref.MAX_CHAIN + 1)
    d64 = idref.declaration(last64.private, ROOT.public, chain64, SERVER, MASTER.private, T0 + 70 * DAY)
    d65 = idref.declaration(last65.private, ROOT.public, chain65, SERVER, MASTER.private, T0 + 70 * DAY)
    alice = _user(ROOT)
    return vector_file(
        "identity/chain-limit",
        SPEC,
        "A chain holds at most 64 rotation statements. The keys of the chain derive from the seeds "
        "SHA-256(\"usir test vector: long chain <n>\")[:16], n from 1; the root is \"alice root\" of "
        "identity/declarations.json.",
        verify=[
            _verify_case("chain-64", d64, alice, MASTER_KEY, "The longest chain allowed."),
            _verify_case("chain-65", d65, alice, MASTER_KEY, "One statement more than allowed."),
        ],
    )


# ---------------------------------------------------------------------------
# identity/key-login.json


def identity_key_login() -> dict[str, Any]:
    challenge = hashlib.sha256(b"usir test vector: key login challenge").digest()
    other = hashlib.sha256(b"usir test vector: another challenge").digest()
    login = idref.key_login(ROOT.private, SERVER, challenge, T0)

    def signed(key: Key = ROOT, server: str = SERVER, chal: bytes = challenge, ts: int = T0,
               **extra: Any) -> dict[str, Any]:
        obj = idref.key_login(key.private, server, chal, ts)
        if extra:
            obj = ref.sign({**{k: v for k, v in obj.items() if k != "sig"}, **extra}, key.private)
        return obj

    skew = idref.MAX_SKEW_MS
    # (id, signature, now, note)
    cases: list[tuple[str, Any, int, str | None]] = [
        ("login", login, T0, None),
        ("ts-limit-past", signed(ts=T0 - skew), T0, "Exactly 10 minutes off is still accepted."),
        ("ts-limit-future", signed(ts=T0 + skew), T0, None),
        ("ts-too-old", signed(ts=T0 - skew - 1), T0, None),
        ("ts-too-new", signed(ts=T0 + skew + 1), T0, None),
        ("other-server", signed(server=OTHER_SERVER), T0, None),
        ("other-challenge", signed(chal=other), T0, None),
        ("wrong-ctx", signed(ctx=idref.DECLARATION_CTX), T0, None),
        ("reauth-signature", idref.key_reauth(ROOT.private, SERVER, challenge, "matrix_uia", T0), T0,
         "A second verification's signature over the same 32 bytes is never a login."),
        ("extra-field", signed(user_id=_user(ROOT)), T0, None),
        ("version-2", signed(v=2), T0, "A later version: the server cannot read it."),
        ("version-0", signed(v=0), T0, None),
        ("short-challenge", signed(challenge=ref.b64url(challenge[:16])), T0, None),
        ("padded-challenge", signed(challenge=ref.b64url(challenge) + "="), T0, None),
        ("challenge-not-string", signed(challenge=1), T0, None),
        ("server-name-not-string", signed(server_name=["hs1.usir.test"]), T0, None),
        ("ts-string", signed(ts=str(T0)), T0, None),
        ("ts-negative", signed(ts=-1), T0, None),
        ("ts-out-of-range", _changed(login, ts=idref.MAX_TS + 1), T0, None),
        ("sig-not-string", _changed(login, sig=1), T0, None),
        ("other-key", signed(key=MALLORY), T0, "Signed by another key than the account's current key."),
        ("tampered-ts", _changed(login, ts=T0 + 1), T0, None),
        ("padded-sig", _changed(login, sig=login["sig"] + "=="), T0, None),
    ]
    out = []
    for case_id, signature, now, note in cases:
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case.update(
            {
                "signature": signature,
                "public_key": ROOT.b64,
                "server_name": SERVER,
                "challenge": ref.b64url(challenge),
                "now_ms": now,
                "result": idref.verify_key_login(signature, ROOT.public, SERVER, challenge, now),
            }
        )
        out.append(case)

    login_text = json.dumps(login)
    text_cases = [
        ("valid-text", login_text, None),
        ("v-float", login_text.replace('"v": 1', '"v": 1.0', 1), None),
        ("ts-float", login_text.replace(f'"ts": {T0}', f'"ts": {T0}.0', 1), None),
        ("duplicate-challenge", login_text.replace('"challenge": ', f'"challenge": "{ref.b64url(other)}", "challenge": ', 1),
         "A parser that keeps either value would see a valid or a wrong challenge."),
        ("lone-surrogate", login_text.replace(f'"server_name": "{SERVER}"', '"server_name": "\\ud800"', 1), None),
        ("not-json", login_text[:-1], None),
    ]
    texts = []
    for case_id, text, note in text_cases:
        case = {"id": case_id}
        if note:
            case["note"] = note
        obj = idref.parse_text(text)
        result = "malformed" if obj is idref.NOT_JSON else idref.verify_key_login(obj, ROOT.public, SERVER, challenge, T0)
        case.update(
            {
                "text": text,
                "public_key": ROOT.b64,
                "server_name": SERVER,
                "challenge": ref.b64url(challenge),
                "now_ms": T0,
                "result": result,
            }
        )
        texts.append(case)
    return vector_file(
        "identity/key-login",
        SPEC,
        "Key-login signatures (usir:key-login:v1) as the server checks them: its own server_name, the "
        "challenge it issued, ts at most 10 minutes off. The server answers every rejection with "
        "USIR_AUTH_KEY_SIGNATURE_INVALID; the reason codes are for the tests. texts holds request bodies "
        "as JSON text, checked after a strict parse. A second verification signs with its own ctx: see "
        "identity/key-reauth.json.",
        key=ROOT.section(),
        cases=out,
        texts=texts,
    )


# ---------------------------------------------------------------------------
# identity/key-reauth.json


def identity_key_reauth() -> dict[str, Any]:
    reauth_id = hashlib.sha256(b"usir test vector: reauth id").digest()
    other = hashlib.sha256(b"usir test vector: another reauth id").digest()
    purpose = "deactivate"
    reauth = idref.key_reauth(ROOT.private, SERVER, reauth_id, purpose, T0)

    def signed(key: Key = ROOT, server: str = SERVER, rid: bytes = reauth_id, what: str = purpose, ts: int = T0,
               **extra: Any) -> dict[str, Any]:
        obj = idref.key_reauth(key.private, server, rid, what, ts)
        if extra:
            obj = ref.sign({**{k: v for k, v in obj.items() if k != "sig"}, **extra}, key.private)
        return obj

    skew = idref.MAX_SKEW_MS
    # (id, signature, purpose started, note)
    cases: list[tuple[str, Any, str, str | None]] = [
        ("deactivate", reauth, purpose, None),
        ("matrix-uia", signed(what="matrix_uia"), "matrix_uia", None),
        ("ts-limit-past", signed(ts=T0 - skew), purpose, "Exactly 10 minutes off is still accepted."),
        ("ts-too-new", signed(ts=T0 + skew + 1), purpose, None),
        ("other-server", signed(server=OTHER_SERVER), purpose, None),
        ("other-reauth-id", signed(rid=other), purpose, "Not the reauth_id this server issued for the account."),
        ("other-purpose", signed(what="matrix_uia"), purpose,
         "Signed to confirm a device removal, presented to deactivate the account."),
        ("unknown-purpose", signed(what="login"), purpose, None),
        ("login-signature", idref.key_login(ROOT.private, SERVER, reauth_id, T0), purpose,
         "A login signature over the reauth_id is never a second verification."),
        ("wrong-ctx", signed(ctx=idref.DECLARATION_CTX), purpose, None),
        ("version-2", signed(v=2), purpose, None),
        ("missing-purpose", ref.sign({k: v for k, v in reauth.items() if k not in ("sig", "purpose")}, ROOT.private),
         purpose, None),
        ("extra-field", signed(user_id=_user(ROOT)), purpose, None),
        ("purpose-not-string", signed(what=1), purpose, None),  # type: ignore[arg-type]
        ("short-reauth-id", signed(reauth_id=ref.b64url(reauth_id[:16])), purpose, None),
        ("ts-out-of-range", _changed(reauth, ts=idref.MAX_TS + 1), purpose, None),
        ("other-key", signed(key=MALLORY), purpose, "Signed by another key than the account's current key."),
        ("tampered-purpose", _changed(reauth, purpose="matrix_uia"), "matrix_uia", None),
        ("padded-sig", _changed(reauth, sig=reauth["sig"] + "=="), purpose, None),
    ]
    out = []
    for case_id, signature, started, note in cases:
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case.update(
            {
                "signature": signature,
                "public_key": ROOT.b64,
                "server_name": SERVER,
                "reauth_id": ref.b64url(reauth_id),
                "purpose": started,
                "now_ms": T0,
                "result": idref.verify_key_reauth(signature, ROOT.public, SERVER, reauth_id, started, T0),
            }
        )
        out.append(case)

    reauth_text = json.dumps(reauth)
    text_cases = [
        ("valid-text", reauth_text, None),
        ("duplicate-purpose", reauth_text.replace('"purpose": ', '"purpose": "matrix_uia", "purpose": ', 1),
         "A parser that keeps either value would see a valid signature or another purpose."),
        ("ts-float", reauth_text.replace(f'"ts": {T0}', f'"ts": {T0}.0', 1), None),
    ]
    texts = []
    for case_id, text, note in text_cases:
        case = {"id": case_id}
        if note:
            case["note"] = note
        obj = idref.parse_text(text)
        result = (
            "malformed"
            if obj is idref.NOT_JSON
            else idref.verify_key_reauth(obj, ROOT.public, SERVER, reauth_id, purpose, T0)
        )
        case.update(
            {
                "text": text,
                "public_key": ROOT.b64,
                "server_name": SERVER,
                "reauth_id": ref.b64url(reauth_id),
                "purpose": purpose,
                "now_ms": T0,
                "result": result,
            }
        )
        texts.append(case)
    return vector_file(
        "identity/key-reauth",
        SPEC,
        "Second-verification signatures (usir:key-reauth:v1) as the server checks them: its own "
        "server_name, the reauth_id it issued for the account, the purpose given to reauth/start, ts at "
        "most 10 minutes off. Every rejection is USIR_AUTH_KEY_SIGNATURE_INVALID; the reason codes are "
        "for the tests. texts holds request bodies as JSON text.",
        key=ROOT.section(),
        cases=out,
        texts=texts,
    )


# ---------------------------------------------------------------------------
# identity/rotation-proof.json


def identity_rotation_proof() -> dict[str, Any]:
    r1 = idref.rotation_statement(ROOT.private, SECOND.public, T0 + DAY)
    r2 = idref.rotation_statement(SECOND.private, THIRD.public, T0 + 2 * DAY)
    now = T0 + DAY + 3_600_000
    proof = idref.rotation_proof(SECOND.private, r1, SERVER, now)

    def proved(key: Key = SECOND, rotation: Any = r1, server: str = SERVER, ts: int = now,
               **extra: Any) -> dict[str, Any]:
        obj = idref.rotation_proof(key.private, rotation, server, ts)
        if extra:
            obj = ref.sign({**{k: v for k, v in obj.items() if k != "sig"}, **extra}, key.private)
        return obj

    skew = idref.MAX_SKEW_MS
    # (id, proof, the account's current key, note)
    cases: list[tuple[str, Any, Key, str | None]] = [
        ("first-rotation", proof, ROOT, "The root key rotated to the second key."),
        ("second-rotation", proved(key=THIRD, rotation=r2), SECOND, None),
        ("ts-limit", proved(ts=now - skew), ROOT, None),
        ("ts-too-old", proved(ts=now - skew - 1), ROOT, None),
        ("signed-by-prev-key", proved(key=ROOT), ROOT,
         "Signed by the key that rotates away: proves nothing about the new key."),
        ("signed-by-another-key", proved(key=MALLORY), ROOT, None),
        ("other-server", proved(server=OTHER_SERVER), ROOT, None),
        ("not-the-current-key", proof, SECOND, "The account's current key is no longer the rotation's prev_key."),
        ("bad-rotation-signature", proved(rotation=_changed(r1, ts=r1["ts"] + DAY)), ROOT, None),
        ("rotation-version-2", proved(rotation=_resign(r1, ROOT, v=2)), ROOT,
         "Any fault of the rotation statement is bad_rotation."),
        ("rotation-same-key", proved(rotation=ref.sign({**{k: v for k, v in r1.items() if k != "sig"},
                                                        "new_key": ROOT.b64}, ROOT.private)), ROOT, None),
        ("rotation-not-object", proved(rotation=[r1]), ROOT, None),
        ("wrong-ctx", proved(ctx=idref.ROTATION_CTX), ROOT, None),
        ("version-2", proved(v=2), ROOT, None),
        ("extra-field", proved(note="x"), ROOT, None),
        ("missing-server-name", ref.sign({k: v for k, v in proof.items() if k not in ("sig", "server_name")},
                                         SECOND.private), ROOT, None),
        ("tampered-rotation", _changed(proof, rotation=r2), SECOND,
         "Another valid rotation statement put in after signing."),
        ("padded-sig", _changed(proof, sig=proof["sig"] + "=="), ROOT, None),
    ]
    out = []
    for case_id, obj, current, note in cases:
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case.update(
            {
                "proof": obj,
                "server_name": SERVER,
                "current_key": current.b64,
                "now_ms": now,
                "result": idref.verify_rotation_proof(obj, SERVER, current.public, now),
            }
        )
        out.append(case)

    # The proof as JSON text, as the server reads it from the request body (C3 rotateKey).
    proof_text = json.dumps(proof)

    def text_with(old: str, replacement: str) -> str:
        assert proof_text.count(old) == 1, old
        return proof_text.replace(old, replacement)

    text_cases: list[tuple[str, str, str | None]] = [
        ("valid-text", proof_text, None),
        ("ts-float", text_with(f'"ts": {now}', f'"ts": {now}.0'), None),
        ("rotation-ts-float", text_with(f'"ts": {r1["ts"]}', f'"ts": {r1["ts"]}.0'),
         "The rotation statement inside is read under the same limits."),
        ("duplicate-server-name", text_with('"server_name": ', f'"server_name": "{OTHER_SERVER}", "server_name": '),
         "A parser that keeps the last value would see a valid proof."),
        ("duplicate-in-rotation", text_with('"new_key": ', f'"new_key": "{MALLORY.b64}", "new_key": '),
         "Inside the rotation statement: a parser that keeps the last value would see a valid proof."),
        ("lone-surrogate", text_with(f'"server_name": "{SERVER}"', '"server_name": "\\ud800"'), None),
        ("not-json", proof_text[:-1], None),
        ("trailing-text", proof_text + " x", None),
    ]
    texts = []
    for case_id, text, note in text_cases:
        case = {"id": case_id}
        if note:
            case["note"] = note
        obj = idref.parse_text(text)
        result = "malformed" if obj is idref.NOT_JSON else idref.verify_rotation_proof(obj, SERVER, ROOT.public, now)
        case.update(
            {
                "text": text,
                "server_name": SERVER,
                "current_key": ROOT.b64,
                "now_ms": now,
                "result": result,
            }
        )
        texts.append(case)
    return vector_file(
        "identity/rotation-proof",
        SPEC,
        "Proofs of possession (usir:key-rotation-proof:v1) that come with a key rotation, as the server "
        "checks them: signed by the rotation's new_key, for this server, from the account's current key. "
        "The server's own bookkeeping (keys it already knows, a full chain) is not covered. texts holds "
        "proofs as JSON text, as the server reads them from the request body, checked after a strict "
        "parse; the rotation statement inside is read under the same rules.",
        keys=[k.section() for k in (ROOT, SECOND, THIRD, MALLORY)],
        cases=out,
        texts=texts,
    )


# ---------------------------------------------------------------------------
# identity/own-chain.json


class BackupKey:
    """A key backup's private key, here the SHA-256 of its name. `text` is how
    m.megolm_backup.v1 holds it: standard base64 without padding."""

    def __init__(self, name: str) -> None:
        self.private = hashlib.sha256(f"usir test vector: {name}".encode()).digest()
        self.text = base64.b64encode(self.private).decode().rstrip("=")

    def item(self, version: str) -> dict[str, str]:
        return {"version": version, "key": self.text}


def _canonical_text(obj: Any) -> str:
    return ref.canonical_json(obj).decode("utf-8")


def identity_own_chain() -> dict[str, Any]:
    r1 = idref.rotation_statement(ROOT.private, SECOND.public, T0 + DAY)
    r2 = idref.rotation_statement(SECOND.private, THIRD.public, T0 + 2 * DAY)
    # Whoever holds the root key signs the first of these, their own key the second.
    stolen = idref.rotation_statement(ROOT.private, MALLORY.public, T0 + DAY)
    joined = idref.rotation_statement(MALLORY.private, THIRD.public, T0 + 2 * DAY)
    back = idref.rotation_statement(SECOND.private, ROOT.public, T0 + 2 * DAY)
    bob = idref.rotation_statement(BOB.private, THIRD.public, T0 + DAY)
    longest, last = _long_chain(idref.MAX_CHAIN)
    alice, alice2 = _user(ROOT), _user(ROOT, OTHER_SERVER)

    def chain_secret(*chain: Any, **extra: Any) -> dict[str, Any]:
        return {"v": 1, "chain": list(chain), **extra}

    def head(case_id: str, user_id: str, current: Key, note: str | None) -> dict[str, Any]:
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case.update({"user_id": user_id, "current_key": current.b64})
        return case

    good = _canonical_text(chain_secret(r1, r2))
    spaced = json.dumps(chain_secret(r1, r2), indent=1)

    def text_with(old: str, replacement: str) -> str:
        assert good.count(old) == 1, old
        return good.replace(old, replacement)

    # (id, text, account, the device's current key, note)
    chain_cases: list[tuple[str, str, str, Key, str | None]] = [
        ("one-rotation", _canonical_text(chain_secret(r1)), alice, SECOND, None),
        ("two-rotations", good, alice, THIRD, None),
        ("another-server", good, alice2, THIRD,
         "The chain names no server: the same one serves the root ID's accounts everywhere."),
        ("not-in-canonical-form", spaced, alice, THIRD, "Written as canonical JSON, read in any form."),
        ("joined-by-someone-else", _canonical_text(chain_secret(stolen, joined)), alice, THIRD,
         "Passes every check, though someone who holds the root key made it: only where a chain is "
         "read from keeps such a one out."),
        ("empty-text", "", alice, THIRD, None),
        ("not-json", good[:-1], alice, THIRD, None),
        ("trailing-text", good + "x", alice, THIRD, None),
        ("not-an-object", _canonical_text([r1, r2]), alice, THIRD, "The bare chain."),
        ("duplicate-chain", text_with('{"chain":', '{"chain":[],"chain":'), alice, THIRD,
         "A parser that keeps the last value would see a valid secret."),
        ("duplicate-in-statement", text_with(f'"new_key":"{THIRD.b64}"', f'"new_key":"{MALLORY.b64}","new_key":"{THIRD.b64}"'),
         alice, THIRD, None),
        ("v-float", good[: -len('"v":1}')] + '"v":1.0}', alice, THIRD, None),
        ("version-2", _canonical_text({"v": 2, "links": []}), alice, THIRD, "A later version, whatever it holds."),
        ("version-0", _canonical_text({**chain_secret(r1, r2), "v": 0}), alice, THIRD, None),
        ("version-true", _canonical_text({**chain_secret(r1, r2), "v": True}), alice, THIRD, None),
        ("version-out-of-range", good[: -len('"v":1}')] + '"v":9007199254740992}', alice, THIRD,
         "Outside the limits of canonical JSON: no later version."),
        ("missing-v", _canonical_text({"chain": [r1, r2]}), alice, THIRD, None),
        ("missing-chain", _canonical_text({"v": 1}), alice, THIRD, None),
        ("extra-field", _canonical_text(chain_secret(r1, r2, master_key=MASTER.b64)), alice, THIRD, None),
        ("chain-empty", _canonical_text(chain_secret()), alice, ROOT,
         "An identity that never rotated has no such secret."),
        ("chain-not-an-array", _canonical_text({"v": 1, "chain": r1}), alice, SECOND, None),
        ("chain-64", _canonical_text(chain_secret(*longest)), alice, last, "As long as a chain gets."),
        ("chain-65", _canonical_text(chain_secret(*[1] * 65)), alice, THIRD,
         "The length comes before the statements."),
        ("statement-not-an-object", _canonical_text(chain_secret(r1, "x")), alice, THIRD, None),
        ("statement-version-2", _canonical_text(chain_secret(r1, _resign(r2, SECOND, v=2))), alice, THIRD, None),
        ("statement-missing-ts", _canonical_text(chain_secret(r1, _without(r2, "ts", SECOND))), alice, THIRD, None),
        ("statement-same-key", _canonical_text(chain_secret(r1, _resign(r2, SECOND, new_key=SECOND.b64))), alice, THIRD, None),
        ("another-identity", _canonical_text(chain_secret(bob)), alice, THIRD, None),
        ("first-statement-missing", _canonical_text(chain_secret(r2)), alice, THIRD,
         "It starts at the second key, not at the root key."),
        ("statements-swapped", _canonical_text(chain_secret(r2, r1)), alice, SECOND, None),
        ("gap", _canonical_text(chain_secret(r1, joined)), alice, THIRD, None),
        ("back-to-the-root-key", _canonical_text(chain_secret(r1, back)), alice, ROOT, None),
        ("changed-signature", _canonical_text(chain_secret(r1, _changed(r2, sig=_flip_sig(r2["sig"])))), alice, THIRD, None),
        ("changed-ts", _canonical_text(chain_secret(r1, _changed(r2, ts=r2["ts"] + DAY))), alice, THIRD, None),
        ("statement-wrong-ctx", _canonical_text(chain_secret(r1, _resign(r2, SECOND, ctx=idref.PROOF_CTX))), alice, THIRD, None),
        ("statement-padded-sig", _canonical_text(chain_secret(r1, _changed(r2, sig=r2["sig"] + "=="))), alice, THIRD,
         "In a chain the encoding is part of the signature's check."),
        ("ends-before-the-current-key", _canonical_text(chain_secret(r1)), alice, THIRD, None),
        ("goes-on-after-the-current-key", good, alice, SECOND, "A later rotation than this device made."),
    ]
    chains = []
    for case_id, text, user_id, current, note in chain_cases:
        case = head(case_id, user_id, current, note)
        result, keys = idref.read_identity_chain(text, user_id, current.public)
        case.update({"text": text, "result": result})
        if result == "valid":
            case["keys"] = [ref.b64url(k) for k in keys]
        chains.append(case)

    old = [BackupKey(f"alice key backup {n}") for n in range(1, 10)]
    newest_first = [old[n - 1].item(str(n)) for n in range(9, 0, -1)]
    one = old[0].item("1")

    def transition(backups: Any, *chain: Any) -> str:
        return _canonical_text(chain_secret(*(chain or (r1, r2)), backups=backups))

    in_key = next(k for k in old if any(c in k.text for c in "+/"))
    # The last character of 32 bytes in base64 holds 4 bits and two zero bits.
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    trailing = one["key"][:-1] + alphabet[alphabet.index(one["key"][-1]) + 1]
    # The account is alice; her current key is the third one, or the last of the longest chain.
    rotation_cases: list[tuple[str, str, str | None]] = [
        ("no-backup", transition([]), None),
        ("one-backup", transition([one]), None),
        ("eight-backups", transition(newest_first[1:]), "As many as fit, newest first."),
        ("backup-key-padded", transition([{**one, "key": one["key"] + "="}]), "Written without padding, read with it too."),
        ("version-not-a-number", transition([old[0].item("b7-\u00e9 1")]), "Whatever string the server gave."),
        ("nine-backups", transition(newest_first), None),
        ("backups-missing", good, "org.usir.identity_chain put in its place."),
        ("backups-null", transition(None), None),
        ("backups-an-object", transition({"1": old[0].text}), None),
        ("backup-not-an-object", transition([old[0].text]), None),
        ("backup-extra-field", transition([{**one, "count": 3}]), None),
        ("backup-without-version", transition([{"key": old[0].text}]), None),
        ("backup-version-an-integer", transition([{**one, "version": 1}]), None),
        ("backup-version-empty", transition([{**one, "version": ""}]), None),
        ("backup-key-31-bytes", transition([{**one, "key": base64.b64encode(old[0].private[:31]).decode().rstrip("=")}]), None),
        ("backup-key-base64url", transition([{"version": "1", "key": ref.b64url(in_key.private)}]),
         "Matrix writes private keys in standard base64."),
        ("backup-key-trailing-bits", transition([{**one, "key": trailing}]),
         "The unused bits of the last character are not zero."),
        ("backup-key-twice-padded", transition([{**one, "key": one["key"] + "=="}]), None),
        ("extra-field", _canonical_text(chain_secret(r1, r2, backups=[one], master_key=MASTER.b64)), None),
        ("chain-empty", _canonical_text({"v": 1, "chain": [], "backups": [one]}), None),
        ("version-2", _canonical_text({"v": 2, "chain": [], "backups": []}), None),
        ("nine-backups-and-a-long-chain", transition(newest_first, *[1] * 65), "The backups come before the length of the chain."),
        ("chain-64", transition(newest_first[1:], *longest), "As long as the secret gets: eight backups and the longest chain."),
        ("chain-65", transition([one], *[1] * 65), None),
        ("another-identity", transition([one], bob), None),
        ("gap", transition([one], r1, joined), None),
        ("changed-signature", transition([one], r1, _changed(r2, sig=_flip_sig(r2["sig"]))), None),
        ("ends-before-the-current-key", transition([one], r1), None),
    ]
    rotations = []
    for case_id, text, note in rotation_cases:
        current = last if case_id == "chain-64" else THIRD
        case = head(case_id, alice, current, note)
        result, keys, backups = idref.read_key_rotation(text, alice, current.public)
        case.update({"text": text, "result": result})
        if result == "valid":
            case["keys"] = [ref.b64url(k) for k in keys]
            case["backups"] = [{"version": v, "private_key_hex": k.hex()} for v, k in backups]
        rotations.append(case)

    d0 = idref.declaration(ROOT.private, ROOT.public, [], SERVER, MASTER.private, T0)
    d1 = idref.declaration(SECOND.private, ROOT.public, [r1], SERVER, MASTER.private, T0 + DAY)
    d2 = idref.declaration(THIRD.private, ROOT.public, [r1, r2], SERVER, MASTER.private, T0 + 2 * DAY)
    declaration_cases: list[tuple[str, Any, str, Key, str | None]] = [
        ("two-rotations", d2, alice, THIRD, None),
        ("never-rotated", d0, alice, ROOT, "The chain is empty, and the root key is the current key."),
        ("changed-master-sig", ref.sign({**{k: v for k, v in d2.items() if k != "sig"}, "master_sig": _flip_sig(d2["master_sig"])},
                                        THIRD.private), alice, THIRD,
         "bad_master_sig for a contact. The own current key signed the chain all the same."),
        ("older-key", d1, alice, THIRD, "Signed by a key this device rotated away from."),
        ("newer-key", d2, alice, SECOND, "Signed by a key this device does not have."),
        ("changed-chain", _changed(d2, chain=[stolen, joined]), alice, THIRD, None),
        ("signed-by-someone-else", _resign(d2, MALLORY), alice, THIRD, None),
        ("another-account", d2, alice2, THIRD, None),
        ("version-2", _resign(d2, THIRD, v=2), alice, THIRD, None),
    ]
    declarations = []
    for case_id, decl, user_id, current, note in declaration_cases:
        case = head(case_id, user_id, current, note)
        result, keys = idref.chain_from_declaration(decl, user_id, current.public)
        case.update({"declaration": decl, "result": result})
        if result == "valid":
            case["keys"] = [ref.b64url(k) for k in keys]
        declarations.append(case)

    return vector_file(
        "identity/own-chain",
        SPEC,
        "Where a phone restored with its mnemonic reads its own rotation chain. identity_chain and "
        "key_rotation hold the JSON text of the two secrets, already decrypted, and declarations the "
        "account's identity declaration: with the account ID and the device's current key, the result and, "
        "when valid, the keys of the chain from the root key on. A result other than valid means there is no "
        "such secret, but one with unsupported_version is neither rewritten nor deleted. The keys derive from "
        "the listed seeds, those of chain-64 after the root from SHA-256(\"usir test vector: long chain <n>\")[:16], "
        "n from 1. The private keys of the old key backups are "
        "SHA-256(\"usir test vector: alice key backup <n>\"), for tests only.",
        keys=[k.section() for k in (ROOT, SECOND, THIRD, MALLORY, BOB)],
        identity_chain=chains,
        key_rotation=rotations,
        declarations=declarations,
    )


# ---------------------------------------------------------------------------
# identity/storage-keys.json


def identity_storage_keys() -> dict[str, Any]:
    password, salt = "correct horse battery", "a salt of Matrix has 32 letters."
    iv, other_iv = bytes(range(16)), bytes(range(16, 32))
    random_key = hashlib.sha256(b"usir test vector: alice recovery key").digest()
    other_key = hashlib.sha256(b"usir test vector: another recovery key").digest()

    def base64_text(data: bytes) -> str:
        return base64.b64encode(data).decode().rstrip("=")

    def described(key: bytes, key_iv: bytes, iterations: int | None = None, key_salt: str = salt) -> dict[str, Any]:
        check = {"iv": base64_text(key_iv), "mac": base64_text(stref.check_value(key, key_iv))}
        return check if iterations is None else {**check, "passphrase": {"salt": key_salt, "iterations": iterations}}

    from_password = stref.password_key(password, salt, 500_000)
    of_password, of_random = described(from_password, iv, 500_000), described(random_key, other_iv)
    changed = bytearray(stref.check_value(random_key, other_iv))
    changed[-1] ^= 1
    too_slow = stref.MAX_ITERATIONS + 1
    # (id, what the user has, the key, whether it opens it, note)
    opens = [
        ("password", {"password": password}, of_password, True, "As a new recovery password is set up."),
        ("another-password", {"password": password + "!"}, of_password, False, None),
        ("another-salt", {"password": password}, {**of_password, "passphrase": {"salt": salt[1:], "iterations": 500_000}}, False, None),
        ("another-count", {"password": password}, {**of_password, "passphrase": {"salt": salt, "iterations": 499_999}}, False, None),
        ("one-iteration", {"password": password}, described(stref.password_key(password, "", 1), iv, 1, ""), True, None),
        ("too-many-iterations", {"password": password}, described(stref.password_key(password, salt, too_slow), iv, too_slow),
         False, "The app does not try more than 1000000: it opens no such key."),
        ("recovery-key", {"recovery_key": stref.recovery_key_text(random_key)}, of_random, True, None),
        ("another-recovery-key", {"recovery_key": stref.recovery_key_text(other_key)}, of_random, False, None),
        ("recovery-key-of-the-password", {"recovery_key": stref.recovery_key_text(from_password)}, of_password, True,
         "What the password is made into, written as a recovery key."),
        ("password-for-a-recovery-key", {"password": password}, described(from_password, iv), False,
         "Nothing says how to make a password into this key."),
        ("changed-check-value", {"recovery_key": stref.recovery_key_text(random_key)},
         {**of_random, "mac": base64_text(bytes(changed))}, False, None),
    ]

    now, before = (sref.master_key_text(key) for key in (MASTER_KEY, OTHER_MASTER_KEY))
    used = {**of_password, "from": "used", "identity": now}
    shown = {**of_random, "from": "shown", "identity": before}
    unknown = {**of_random, "from": "shown"}
    good = stref.storage_keys_secret(used, shown, unknown)

    def secret(**changes: Any) -> str:
        return _canonical_text({"v": 1, "keys": [used], **changes})

    def one(**changes: Any) -> str:
        return secret(keys=[{name: value for name, value in {**used, **changes}.items() if value is not None}])

    # (id, text, note)
    texts = [
        ("three-keys", good, "The example of storage-keys-secret.schema.json."),
        ("no-keys", secret(keys=[]), None),
        ("used-with-two-identities", secret(keys=[used, {**used, "identity": before}]), "One for each identity."),
        ("not-in-canonical-form", json.dumps(json.loads(good), indent=1), "Read in any form."),
        ("fields-of-a-later-version", _canonical_text({"v": 1, "keys": [{**used, "since": 1}], "since": 1}),
         "What a reader does not know does not matter."),
        ("version-2", _canonical_text({"v": 2, "keys": "in another way"}), "A later version, whatever it holds: not written over."),
        ("empty-text", "", None),
        ("not-json", good[:-1], None),
        ("not-an-object", _canonical_text([used]), None),
        ("missing-v", _canonical_text({"keys": [used]}), None),
        ("version-0", secret(v=0), None),
        ("version-text", secret(v="1"), None),
        ("missing-keys", _canonical_text({"v": 1}), None),
        ("keys-not-an-array", secret(keys=used), None),
        ("a-key-not-an-object", secret(keys=["used"]), None),
        ("missing-iv", one(iv=None), None),
        ("missing-mac", one(mac=None), None),
        ("missing-from", one(**{"from": None}), None),
        ("used-without-an-identity", one(identity=None), None),
        ("from-something-else", one(**{"from": "seen"}), "A new way to know a key needs a new version."),
        ("typed", one(**{"from": "typed"}, identity=None), "What the user has only typed stays on the phone where that was."),
        ("salt-not-text", one(passphrase={"salt": 1, "iterations": 1}), None),
        ("missing-iterations", one(passphrase={"salt": salt}), None),
        ("iterations-negative", one(passphrase={"salt": salt, "iterations": -1}), None),
    ]

    def case_of(case_id: str, note: str | None, **fields: Any) -> dict[str, Any]:
        return {"id": case_id, **({"note": note} if note else {}), **fields}

    read = []
    for case_id, text, note in texts:
        got = stref.read_storage_keys_secret(text)
        result = {"result": got} if isinstance(got, str) else {"result": "valid", "keys": got}
        read.append(case_of(case_id, note, text=text, **result))
    return vector_file(
        "identity/storage-keys",
        SPEC,
        "By what a device knows the recovery keys and recovery passwords of a regular account again. opens: whether "
        "what the user has opens the key of Matrix secret storage that this is of, a recovery_key or a password, "
        "which is already normalized. secret: the JSON text of the secret org.usir.storage_keys, already decrypted, "
        "with the result and, when valid, its keys without fields that a reader does not know. A result other than "
        "valid means there is no such secret, but one with unsupported_version is not rewritten.",
        opens=[case_of(case_id, note, **has, key=key, opens=result) for case_id, has, key, result, note in opens],
        secret=read,
    )


# ---------------------------------------------------------------------------
# oidc-nonce/reauth.json


def oidc_reauth() -> dict[str, Any]:
    ids = [("zeros", bytes(32)), ("ones", bytes([0xFF] * 32)), ("counting", bytes(range(32)))]
    cases = []
    for id_name, reauth_id in ids:
        for server in (SERVER, OTHER_SERVER, "usir.example"):
            preimage = idref.oidc_reauth_nonce_preimage(reauth_id, server)
            cases.append(
                {
                    "id": f"{id_name}@{server}",
                    "reauth_id": ref.b64url(reauth_id),
                    "server_name": server,
                    "preimage_hex": preimage.hex(),
                    "sha256_hex": hashlib.sha256(preimage).hexdigest(),
                    "nonce": idref.oidc_reauth_nonce(reauth_id, server),
                    "login_nonce": ref.oidc_nonce(reauth_id, server),
                }
            )
    refused = []
    for case_id, server, note in [
        ("upper-case-server-name", "HS1.usir.test", "Server names are lower case, as in signatures."),
        ("trailing-newline", SERVER + "\n", None),
        ("empty-server-name", "", None),
        ("server-name-with-path", SERVER + "/x", None),
    ]:
        try:
            idref.oidc_reauth_nonce_preimage(bytes(32), server)
        except ValueError as e:
            assert str(e) == "invalid_server_name"
        else:
            raise AssertionError(case_id)
        case = {"id": case_id}
        if note:
            case["note"] = note
        case.update({"reauth_id": ref.b64url(bytes(32)), "server_name": server, "error": "invalid_server_name"})
        refused.append(case)
    return vector_file(
        "oidc-nonce/reauth",
        "contracts/formats/oidc-nonce.md",
        "Nonce of a second verification with Google or Apple: base64url(SHA-256('usir:oidc-reauth:v1' || "
        "reauth_id (32 bytes) || server name (UTF-8))). login_nonce is what the same 32 bytes give as a "
        "login nonce: always different, so a token of one never passes for the other. refused: server "
        "names the app never puts in a nonce (not by account-id.md, or not in lower case).",
        cases=cases,
        refused=refused,
    )


# ---------------------------------------------------------------------------
# links/links.json

LINKS_SPEC = "contracts/formats/links.md"


def _test_bytes(label: str, size: int = 32) -> bytes:
    return hashlib.sha256(f"usir test vector: {label}".encode()).digest()[:size]


def _space_id(label: str) -> str:
    return "!" + ref.b64url(_test_bytes(label))


def _addresses_b64(entries: list[tuple[int, bytes, int]]) -> str:
    """Raw address entries, also ones the format forbids: (family byte, address bytes, port)."""
    return ref.b64url(b"".join(bytes([family]) + raw + port.to_bytes(2, "big") for family, raw, port in entries))


def _x25519_public(label: str) -> bytes:
    """The X25519 public key of a test private key, as a new phone shows it."""
    from nacl.bindings import crypto_scalarmult_base

    return crypto_scalarmult_base(_test_bytes(label))


def links_links() -> dict[str, Any]:
    consts = lref.constants()
    domain, scheme = consts["website_domain"], consts["link_scheme"]
    web = f"https://{domain}"

    key_account = ref.user_id(ref.key_localpart(ROOT.public), SERVER)
    regular_account = ref.user_id(ref.regular_localpart(_test_bytes("regular account", 10)), OTHER_SERVER)
    master = _test_bytes("cross-signing master key alice")
    master_b64 = ref.b64url(master)
    # A key identity's link carries its current key: the root key until the first rotation.
    current_b64 = ROOT.b64
    space = _space_id("space 1")
    device = "ABCDEFGHIJKLMNOP"
    one_time = _test_bytes("migration key")
    one_time_b64 = ref.b64url(one_time)
    public = _x25519_public("migration private key")
    public_b64 = ref.b64url(public)
    lan = [("192.168.1.20", 40123), ("fd00::20", 40123)]
    lan_b64 = lref.encode_addresses(lan)
    state = ref.b64url(_test_bytes("oidc state"))
    # Not a real token: three base64url parts, as an ID token looks.
    id_token = ".".join(ref.b64url(_test_bytes(f"id token part {i}", 24)) for i in range(3))

    # -- build: links written from their parts ------------------------------------------
    users = [
        ("user-key-identity", key_account, master, ROOT.public,
         "A key identity's link carries its current key; never rotated, that is the root key."),
        ("user-key-identity-rotated", key_account, master, SECOND.public,
         "After the server accepted a rotation, the new key."),
        ("user-regular", regular_account, master, None, "Any other account's link has two segments."),
        ("user-other-server", "@alice:matrix.example", master, None, "An account of a server U社 does not run."),
        ("user-port", ref.user_id(ref.key_localpart(ROOT.public), "hs1.usir.test:8448"), master, ROOT.public, None),
        ("user-ipv6-server", "@alice:[2001:db8::1]:8448", master, None, "The brackets of an IPv6 literal are encoded."),
        ("user-needs-encoding", "@a/b+c=d:other.example", master, None, "/, + and = in a localpart are encoded."),
    ]
    communities = [
        ("community", SERVER, space, None),
        ("community-port", "hs2.usir.test:8448", _space_id("space 2"), None),
        ("community-ipv6-server", "[2001:db8::2]", _space_id("space 3"), None),
    ]
    migrations = [
        ("migration-two-addresses", key_account, device, public, one_time, lan, None),
        ("migration-one-address", regular_account, "ZYXWVUTSRQPONMLK", _x25519_public("migration private key 2"),
         _test_bytes("migration key 2"), [("10.0.0.7", 51000)], None),
        ("migration-four-addresses", key_account, device, _x25519_public("migration private key 3"),
         _test_bytes("migration key 3"),
         [("192.168.1.20", 40123), ("10.0.0.7", 40124), ("fd00::20", 40123), ("2001:db8::20", 65535)],
         "The most addresses a code holds."),
    ]
    build: list[dict[str, Any]] = []
    for case_id, user_id, key, current, note in users:
        case: dict[str, Any] = {"id": case_id, "kind": "user"}
        if note:
            case["note"] = note
        case["fields"] = {"user_id": user_id, "master_key": ref.b64url(key)}
        if current is not None:
            case["fields"]["current_key"] = ref.b64url(current)
        case["web_link"] = lref.user_link(domain, user_id, key, current)
        case["app_link"] = lref.user_link(domain, user_id, key, current, scheme)
        build.append(case)
    for case_id, server_name, space_id, note in communities:
        case = {"id": case_id, "kind": "community"}
        if note:
            case["note"] = note
        case["fields"] = {"server_name": server_name, "space_id": space_id}
        case["web_link"] = lref.community_link(domain, server_name, space_id)
        case["app_link"] = lref.community_link(domain, server_name, space_id, scheme)
        build.append(case)
    for case_id, user_id, device_id, public_key, key, addresses, note in migrations:
        case = {"id": case_id, "kind": "migration"}
        if note:
            case["note"] = note
        case["fields"] = {
            "version": lref.MIGRATION_VERSION,
            "user_id": user_id,
            "device_id": device_id,
            "public_key": ref.b64url(public_key),
            "key": ref.b64url(key),
            "addresses": [{"ip": ip, "port": port} for ip, port in addresses],
        }
        case["app_link"] = lref.migration_link(scheme, user_id, device_id, public_key, key, addresses)
        build.append(case)

    # -- parse ----------------------------------------------------------------------------
    user_fragment = f"{key_account}/{master_b64}/{current_b64}"
    community_fragment = f"{SERVER}/{space}"
    migration_fragment = f"1/{key_account}/{device}/{public_b64}/{one_time_b64}/{lan_b64}"
    # Everything of a migration code before its addresses.
    m_head = f"{scheme}://m#1/{key_account}/{device}/{public_b64}/{one_time_b64}"
    oidc = f"state={state}&id_token={id_token}"
    long_key = ref.b64url(_test_bytes("thirty-one bytes", 31))
    padded_key = master_b64 + "="
    standard_key = ref.b64url(bytes([0xFB] * 32)).replace("-", "+").replace("_", "/")
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    odd_key = master_b64[:-1] + alphabet[(alphabet.index(master_b64[-1]) & ~0xF) | 1]
    ipv4 = bytes([192, 168, 1, 20])
    ipv6 = ipaddress_bytes("fd00::20")

    cases: list[tuple[str, str, str | None]] = []
    for b in build:
        for field in ("web_link", "app_link"):
            if field in b:
                cases.append((f"{b['id']}-{'web' if field == 'web_link' else 'app'}", b[field], None))
    cases += [
        # Recognising the kind
        ("upper-case-scheme-and-host", f"HTTPS://{domain.upper()}/u#{user_fragment}", "Scheme and host ignore case."),
        ("upper-case-app-link", f"{scheme.upper()}://U#{user_fragment}", None),
        ("query-on-web-link", f"{web}/u?from=singlemessage&isappinstalled=0#{user_fragment}",
         "Chat apps add query parameters; they are not read."),
        ("query-on-app-link", f"{scheme}://c?x=1#{community_fragment}", None),
        ("oidc-web-link", f"{web}/oidc#{oidc}", "The callback address itself, when the system hands it to the app."),
        ("other-domain", f"https://other.example/u#{user_fragment}", None),
        ("subdomain", f"https://www.{domain}/u#{user_fragment}", None),
        ("port", f"https://{domain}:443/u#{user_fragment}", None),
        ("user-info", f"https://someone@{domain}/u#{user_fragment}", None),
        ("http", f"http://{domain}/u#{user_fragment}", None),
        ("upper-case-path", f"{web}/U#{user_fragment}", "The path is case-sensitive."),
        ("trailing-slash", f"{web}/u/#{user_fragment}", None),
        ("longer-path", f"{web}/user#{user_fragment}", None),
        ("prefix-path", f"{web}/updates#{user_fragment}", "Paths are whole, not prefixes."),
        ("migration-on-web", f"{web}/m#{migration_fragment}", "A migration code has no web link."),
        ("root-path", f"{web}#{user_fragment}", None),
        ("unknown-app-kind", f"{scheme}://x#{user_fragment}", None),
        ("app-link-with-path", f"{scheme}://u/#{user_fragment}", None),
        ("app-link-without-slashes", f"{scheme}:u#{user_fragment}", None),
        ("full-width-scheme", f"\uff55\uff53\uff49\uff52://u#{user_fragment}",
         "Only ASCII letters ignore case; nothing is folded or normalised."),
        ("not-a-link", "hello", None),
        ("empty", "", None),
        ("leading-space", f" {web}/u#{user_fragment}", "White space around a pasted or scanned link is trimmed."),
        ("trailing-newline", f"{web}/c#{community_fragment}\n", None),
        ("surrounding-tab-and-crlf", f"\t{scheme}://u#{user_fragment}\r\n", None),
        ("only-white-space", " \t\r\n", None),
        ("no-break-space", f"\u00a0{web}/u#{user_fragment}", "Only ASCII white space is trimmed."),
        ("zero-width-space", f"{web}/u#{user_fragment}\u200b", "Not white space: a character a fragment cannot hold."),
        ("too-long", f"{web}/u#{'a' * (lref.MAX_LINK_BYTES - len(web) - 3 + 1)}", "One byte over 8192."),
        ("longest", f"{web}/u#{'a' * (lref.MAX_LINK_BYTES - len(web) - 3)}", "Exactly 8192 bytes: read, then malformed."),
        ("too-long-in-utf8-only", f"{web}/u#{'é' * ((lref.MAX_LINK_BYTES - len(web) - 3) // 2 + 1)}",
         "More than 8192 bytes of UTF-8 but fewer than 8192 UTF-16 code units: too long, whatever the language counts."),
        ("longest-trimmed", f"  {web}/u#{'a' * (lref.MAX_LINK_BYTES - len(web) - 3)}\n",
         "8192 bytes once trimmed: the white space does not count."),
        # Fragment and encoding
        ("no-fragment", f"{web}/u", None),
        ("empty-fragment", f"{web}/u#", None),
        ("encoded-at-and-colon",
         f"{web}/u#%40{key_account[1:].replace(':', '%3a', 1)}/{master_b64}/{current_b64}",
         "Encoding does not change what is read; hex digits in either case."),
        ("encoded-key", f"{web}/u#{key_account}/%{ord(master_b64[0]):02X}{master_b64[1:]}/{current_b64}", None),
        ("encoded-slash-in-segment", f"{web}/u#{key_account}%2F{master_b64}/{current_b64}",
         "%2F is part of the segment, not a separator."),
        ("bad-percent", f"{web}/u#{user_fragment}%4", None),
        ("bad-percent-hex", f"{web}/u#%zz{key_account[1:]}/{master_b64}/{current_b64}", None),
        ("raw-space", f"{web}/u#{key_account} /{master_b64}/{current_b64}", None),
        ("raw-bracket", f"{web}/u#@alice:[2001:db8::1]:8448/{master_b64}", "Brackets must be encoded."),
        ("second-hash", f"{web}/u#{user_fragment}#x", None),
        ("query-after-hash", f"{web}/u#{user_fragment}?x=1", "A ? after the # belongs to the fragment."),
        ("non-ascii", f"{web}/u#{key_account}\u00e9/{master_b64}/{current_b64}", None),
        ("bad-utf8", f"{web}/u#{key_account}%FF/{master_b64}/{current_b64}", None),
        ("byte-order-mark", f"{web}/u#%EF%BB%BF{key_account}/{master_b64}/{current_b64}",
         "A byte order mark (U+FEFF) in front of a segment is a character like any other: it stays, "
         "and the segment is not a user ID. A decoder that drops it reads another link."),
        ("byte-order-mark-in-community-link", f"{web}/c#{SERVER}/%EF%BB%BF{space}", None),
        # User links
        ("user-one-segment", f"{web}/u#{key_account}", None),
        ("user-key-identity-without-current-key", f"{web}/u#{key_account}/{master_b64}",
         "A key identity's link must carry its current key."),
        ("user-four-segments", f"{web}/u#{user_fragment}/x", None),
        ("user-trailing-slash", f"{web}/u#{user_fragment}/", None),
        ("user-regular-with-current-key", f"{web}/u#{regular_account}/{master_b64}/{current_b64}",
         "Only key identities have a current key."),
        ("user-other-server-with-current-key", f"{web}/u#@alice:matrix.example/{master_b64}/{current_b64}", None),
        ("user-key-like-upper-case", f"{web}/u#@K{key_account[2:]}/{master_b64}/{current_b64}",
         "Not a user ID: localparts are lower case."),
        ("user-key-identity-33-characters",
         f"{web}/u#@{key_account[1:].replace(':', 'a:', 1)}/{master_b64}",
         "k and 33 characters is not a key identity: two segments, as for any account."),
        ("user-current-key-31-bytes", f"{web}/u#{key_account}/{master_b64}/{long_key}", None),
        ("user-current-key-padded", f"{web}/u#{key_account}/{master_b64}/{current_b64}=", None),
        ("user-current-key-empty", f"{web}/u#{key_account}/{master_b64}/", None),
        ("user-no-at", f"{web}/u#{key_account[1:]}/{master_b64}/{current_b64}", None),
        ("user-upper-case-localpart", f"{web}/u#@Alice:matrix.example/{master_b64}", None),
        ("user-empty-localpart", f"{web}/u#@:matrix.example/{master_b64}", None),
        ("user-bad-server-name", f"{web}/u#@alice:bad_name.example/{master_b64}", None),
        ("user-upper-case-server-name", f"{web}/u#@alice:Matrix.example/{master_b64}",
         "Server names are lower case only, so one server has one way to be written."),
        ("user-upper-case-ipv6-server", f"{web}/u#@alice:%5B2001:DB8::1%5D:8448/{master_b64}", None),
        ("user-no-server-name", f"{web}/u#@alice/{master_b64}", None),
        ("user-id-256", f"{web}/u#@{'a' * (255 - len(':matrix.example'))}:matrix.example/{master_b64}",
         "256 characters, one too many."),
        ("user-id-255", f"{web}/u#@{'a' * (254 - len(':matrix.example'))}:matrix.example/{master_b64}", None),
        ("user-key-31-bytes", f"{web}/u#{key_account}/{long_key}/{current_b64}", None),
        ("user-key-padded", f"{web}/u#{key_account}/{padded_key}/{current_b64}", None),
        ("user-key-standard-alphabet", f"{web}/u#{key_account}/{standard_key}/{current_b64}", None),
        ("user-key-trailing-bits", f"{web}/u#{key_account}/{odd_key}/{current_b64}", "Non-zero trailing bits."),
        # Community links
        ("community-one-segment", f"{web}/c#{SERVER}", None),
        ("community-no-bang", f"{web}/c#{SERVER}/{space[1:]}", None),
        ("community-short-space-id", f"{web}/c#{SERVER}/{space[:-1]}", None),
        ("community-old-room-id", f"{web}/c#{SERVER}/!abcdefghijklmnop:{SERVER}", "Only room version 12 spaces."),
        ("community-bad-server-name", f"{web}/c#bad_name.example/{space}", None),
        ("community-upper-case-server-name", f"{web}/c#HS1.usir.test/{space}", None),
        ("community-encoded-bang", f"{web}/c#{SERVER}/%21{space[1:]}", None),
        # Migration codes
        ("migration-version-2", f"{scheme}://m#2/{key_account}", "The rest is not looked at."),
        ("migration-version-0", f"{scheme}://m#0/{key_account}/{device}/{public_b64}/{one_time_b64}/{lan_b64}", None),
        ("migration-version-leading-zero",
         f"{scheme}://m#01/{key_account}/{device}/{public_b64}/{one_time_b64}/{lan_b64}", None),
        ("migration-version-not-a-number",
         f"{scheme}://m#v1/{key_account}/{device}/{public_b64}/{one_time_b64}/{lan_b64}", None),
        ("migration-version-ten-digits", f"{scheme}://m#1000000000/{key_account}", None),
        ("migration-version-only", f"{scheme}://m#1", None),
        ("migration-without-public-key", f"{scheme}://m#1/{key_account}/{device}/{one_time_b64}/{lan_b64}",
         "Five segments, as before the new phone's public key was added: malformed."),
        ("migration-seven-segments", f"{scheme}://m#{migration_fragment}/x", None),
        ("migration-upper-case-server-name",
         f"{scheme}://m#1/@alice:HS1.usir.test/{device}/{public_b64}/{one_time_b64}/{lan_b64}", None),
        ("migration-lower-case-device",
         f"{scheme}://m#1/{key_account}/{device.lower()}/{public_b64}/{one_time_b64}/{lan_b64}", None),
        ("migration-short-device",
         f"{scheme}://m#1/{key_account}/{device[:-1]}/{public_b64}/{one_time_b64}/{lan_b64}", None),
        ("migration-zero-public-key",
         f"{scheme}://m#1/{key_account}/{device}/{ref.b64url(bytes(32))}/{one_time_b64}/{lan_b64}", None),
        ("migration-short-public-key",
         f"{scheme}://m#1/{key_account}/{device}/{ref.b64url(public[:31])}/{one_time_b64}/{lan_b64}", None),
        ("migration-short-key",
         f"{scheme}://m#1/{key_account}/{device}/{public_b64}/{ref.b64url(one_time[:16])}/{lan_b64}", None),
        ("migration-keys-swapped", f"{scheme}://m#1/{key_account}/{device}/{one_time_b64}/{public_b64}/{lan_b64}",
         "Both are 32 bytes: read, with the wrong key in each place; the handshake then fails."),
        ("migration-no-addresses", f"{m_head}/", None),
        ("migration-five-addresses", f"{m_head}/"
         + _addresses_b64([(4, bytes([10, 0, 0, i]), 40000) for i in range(1, 6)]), None),
        ("migration-unknown-family", f"{m_head}/" + _addresses_b64([(5, ipv4, 40123)]), None),
        ("migration-truncated-address", f"{m_head}/" + ref.b64url(bytes([4]) + ipv4 + bytes([0x9C])), None),
        ("migration-port-0", f"{m_head}/" + _addresses_b64([(4, ipv4, 0)]), None),
        ("migration-zero-ipv4", f"{m_head}/" + _addresses_b64([(4, bytes(4), 40123)]), None),
        ("migration-zero-ipv6", f"{m_head}/" + _addresses_b64([(6, bytes(16), 40123)]), None),
        ("migration-ipv4-mapped", f"{m_head}/" + _addresses_b64([(6, bytes(10) + b"\xff\xff" + ipv4, 40123)]), None),
        ("migration-loopback-ipv4", f"{m_head}/" + _addresses_b64([(4, bytes([127, 0, 0, 1]), 40123)]), None),
        ("migration-loopback-ipv4-other", f"{m_head}/" + _addresses_b64([(4, bytes([127, 1, 2, 3]), 40123)]),
         "All of 127.0.0.0/8."),
        ("migration-loopback-ipv6", f"{m_head}/" + _addresses_b64([(6, bytes(15) + b"\x01", 40123)]), None),
        ("migration-multicast-ipv4", f"{m_head}/" + _addresses_b64([(4, bytes([224, 0, 0, 1]), 40123)]), None),
        ("migration-multicast-ipv6", f"{m_head}/" + _addresses_b64([(6, ipaddress_bytes("ff02::1"), 40123)]), None),
        ("migration-broadcast", f"{m_head}/" + _addresses_b64([(4, bytes([255] * 4), 40123)]), None),
        ("migration-link-local-ipv6", f"{m_head}/" + _addresses_b64([(6, ipaddress_bytes("fe80::1"), 40123)]),
         "Needs a zone, which a code cannot carry."),
        ("migration-forbidden-after-good", f"{m_head}/"
         + _addresses_b64([(4, ipv4, 40123), (4, bytes([127, 0, 0, 1]), 40123)]), "One forbidden address spoils the code."),
        ("migration-link-local-ipv4", f"{m_head}/" + _addresses_b64([(4, bytes([169, 254, 1, 2]), 40123)]),
         "Allowed: IPv4 link-local works without a zone."),
        ("migration-public-ipv4", f"{m_head}/" + _addresses_b64([(4, bytes([8, 8, 8, 8]), 40123)]),
         "Allowed by the format; the old phone dials only addresses in a subnet of its own interfaces."),
        ("migration-duplicate-address", f"{m_head}/" + _addresses_b64([(4, ipv4, 40123), (4, ipv4, 40123)]), None),
        ("migration-same-address-other-port", f"{m_head}/"
         + _addresses_b64([(4, ipv4, 40123), (4, ipv4, 40124), (6, ipv6, 40123)]), "Same address, two ports: allowed."),
        # Third-party login
        ("oidc-token", f"{scheme}://oidc#{oidc}", None),
        ("oidc-apple", f"{scheme}://oidc#code=c0de&id_token={id_token}&state={state}",
         "Apple adds code, which is not read."),
        ("oidc-extra-items", f"{scheme}://oidc#state={state}&&id_token={id_token}&authuser=0&prompt=none", None),
        ("oidc-cancelled", f"{scheme}://oidc#error=user_cancelled_authorize&state={state}", None),
        ("oidc-error-with-space", f"{scheme}://oidc#error=access+denied&error_description=x&state={state}",
         "+ is a space."),
        ("oidc-encoded-state", f"{scheme}://oidc#state=%{ord(state[0]):02x}{state[1:]}&id_token={id_token}", None),
        ("oidc-empty", f"{scheme}://oidc#", None),
        ("oidc-no-state", f"{scheme}://oidc#id_token={id_token}", None),
        ("oidc-two-states", f"{scheme}://oidc#{oidc}&state={state}", None),
        ("oidc-short-state", f"{scheme}://oidc#state={state[:-1]}&id_token={id_token}", None),
        ("oidc-token-and-error", f"{scheme}://oidc#{oidc}&error=access_denied", None),
        ("oidc-neither", f"{scheme}://oidc#state={state}", None),
        ("oidc-two-tokens", f"{scheme}://oidc#{oidc}&id_token={id_token}", None),
        ("oidc-token-two-parts", f"{scheme}://oidc#state={state}&id_token={id_token.rsplit('.', 1)[0]}", None),
        ("oidc-error-quote", f"{scheme}://oidc#state={state}&error=%22", "The quote is not an error-code character."),
        ("oidc-error-128", f"{scheme}://oidc#state={state}&error={'e' * 128}", None),
        ("oidc-error-129", f"{scheme}://oidc#state={state}&error={'e' * 129}", None),
        ("oidc-bad-percent", f"{scheme}://oidc#state={state}&id_token={id_token}%", None),
        ("oidc-raw-space", f"{scheme}://oidc#state={state}&id_token= {id_token}", None),
    ]
    parse: list[dict[str, Any]] = []
    seen: set[str] = set()
    for case_id, link, note in cases:
        assert case_id not in seen, case_id
        seen.add(case_id)
        case = {"id": case_id}
        if note:
            case["note"] = note
        case["link"] = link
        trimmed = link.strip(lref.WHITESPACE)
        found = lref._kind(trimmed, domain, scheme)
        case["web"] = bool(
            found and found[0] in ("user", "community") and lref._lower(trimmed).startswith("https://")
        )
        result = lref.parse(link, domain, scheme)
        if isinstance(result, str):
            case["result"] = result
        else:
            case["result"] = "valid"
            case["kind"] = result.pop("kind")
            case["fields"] = result
        parse.append(case)
    return vector_file(
        "links/links",
        LINKS_SPEC,
        "User links, community links, migration codes and the hand-back of a third-party login. build gives "
        "the links written from their parts; parse gives what reading a link yields, or the reason code. "
        "web marks the cases the website's redirect page reads too.",
        website_domain=domain,
        link_scheme=scheme,
        build=build,
        parse=parse,
    )


def ipaddress_bytes(text: str) -> bytes:
    import ipaddress

    return ipaddress.ip_address(text).packed


# ---------------------------------------------------------------------------
# sealed/sealed.json


def sealed_sealed() -> dict[str, Any]:
    # The record key and nonce of the examples in sealed-record.schema.json and
    # org.usir.dm.peer: bytes 0 to 31 and 0 to 23. Public test values only.
    key = bytes(range(32))
    other_key = bytes(range(32, 64))
    user = "@uaaaaaaaaaaaaaaaa:hs1.usir.test"
    other_user = "@ubbbbbbbbbbbbbbbb:hs1.usir.test"
    room = "!pR7tY1uI3oP5aS7dF9gH1jK3lZ5xC7vB9nM1qW3eR5t"
    other_room = _space_id("sealed other room")
    ctx = sref.DM_PEER_CTX
    other_ctx = "usir:other-record:v1"
    peer = ref.user_id(ref.key_localpart(BOB.public), SERVER)
    # The plaintext example of org.usir.dm.peer.
    confirmed = {
        "v": 1,
        "room_id": room,
        "peer": "@kntpzws6lmootdoeeopwrjolmhcwhysu4:hs1.usir.test",
        "peer_master_key": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        "chain_end": {"length": 0, "key": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"},
        "declaration_ts": T0 - DAY,
        "source": "confirmed",
        "updated_ts": T0,
    }
    membership = {
        "v": 1,
        "room_id": room,
        "peer": peer,
        "peer_master_key": ref.b64url(_test_bytes("sealed peer master key")),
        "source": "membership",
        "updated_ts": T0 + 3_600_000,
    }
    unicode_record = {"v": 1, "room_id": room, "note": "备注：对方换过手机 🙂", "list": [1, -2, ref.MAX_SAFE_INTEGER]}

    keys = {"record": key, "other": other_key}
    derive = [
        {
            "key": name,
            "encryption_key": ref.b64url(sref.encryption_key(value)),
            "kid": ref.b64url(sref.key_id(value)),
        }
        for name, value in keys.items()
    ]

    seals = []
    sealed_of: dict[str, dict[str, Any]] = {}
    for case_id, nonce, record, note in [
        ("dm-peer-confirmed", bytes(range(24)), confirmed, "The example of sealed-record.schema.json and org.usir.dm.peer."),
        ("dm-peer-membership", _test_bytes("sealed nonce 2", 24), membership, None),
        ("unicode", _test_bytes("sealed nonce 3", 24), unicode_record, "Non-ASCII text is UTF-8 in the plaintext."),
        ("smallest", _test_bytes("sealed nonce 4", 24), {"room_id": room}, None),
    ]:
        sealed = sref.seal(key, nonce, ctx, user, room, record)
        sealed_of[case_id] = sealed
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case.update(
            {
                "key": "record",
                "ctx": ctx,
                "user_id": user,
                "room_id": room,
                "nonce": ref.b64url(nonce),
                "record": record,
                "plaintext": ref.canonical_json(record).decode("utf-8"),
                "additional_data": sref.additional_data(ctx, user, room).decode("utf-8"),
                "sealed": sealed,
            }
        )
        seals.append(case)

    base = sealed_of["dm-peer-confirmed"]
    raw = ref.b64url_decode(base["ciphertext"])

    def with_ciphertext(data: bytes) -> dict[str, Any]:
        return {**base, "ciphertext": ref.b64url(data)}

    def without(name: str) -> dict[str, Any]:
        return {k: v for k, v in base.items() if k != name}

    def flip(data: bytes, index: int) -> bytes:
        changed = bytearray(data)
        changed[index] ^= 0x01
        return bytes(changed)

    def sealed_plaintext(text: bytes, label: str) -> dict[str, Any]:
        return sref.seal_bytes(key, _test_bytes(label, 24), ctx, user, room, text)

    # A ciphertext whose length leaves unused bits in its last character, with one
    # of them set: not the canonical encoding.
    loose = next(c["sealed"] for c in seals if len(ref.b64url_decode(c["sealed"]["ciphertext"])) % 3)
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    last = loose["ciphertext"][-1]
    trailing = {**loose, "ciphertext": loose["ciphertext"][:-1] + alphabet[alphabet.index(last) | 1]}
    kid_last = base["kid"][-1]
    kid_trailing = {**base, "kid": base["kid"][:-1] + alphabet[alphabet.index(kid_last) | 1]}
    standard_b64 = with_ciphertext(raw)
    standard_b64["ciphertext"] = standard_b64["ciphertext"].replace("-", "+").replace("_", "/")
    assert standard_b64["ciphertext"] != base["ciphertext"], "the example's ciphertext has a - or _"
    sealed_by_other = sref.seal(other_key, _test_bytes("sealed other key", 24), ctx, user, room, confirmed)

    # (id, note, sealed, overrides of the reader's key, user, room, ctx)
    opens: list[tuple[str, str | None, Any, dict[str, Any]]] = [
        (f"valid-{case['id']}", None, case["sealed"], {}) for case in seals
    ]
    opens += [
        # 1. malformed: not an object, or outside the limits of canonical JSON (more in texts)
        ("not-an-object", None, [base], {}),
        ("a-string", None, base["ciphertext"], {}),
        (
            "v-out-of-range",
            "An integer beyond the limits of canonical JSON: malformed, not a newer format.",
            {**base, "v": ref.MAX_SAFE_INTEGER + 1},
            {},
        ),
        (
            "newer-format-out-of-range",
            "A newer format keeps to the limits of canonical JSON too.",
            {"v": 2, "format": "usir-sealed-v2", "box": ref.MAX_SAFE_INTEGER + 1},
            {},
        ),
        # 2. newer_format: never rewritten
        ("format-v2", "A newer app on another device of the account wrote it.", {**base, "format": "usir-sealed-v2"}, {}),
        ("v-2", None, {**base, "v": 2}, {}),
        ("v-2-other-fields", "A newer format may have other fields.", {"v": 2, "format": "usir-sealed-v2", "box": "x"}, {}),
        # 3. malformed
        ("other-format", "Not a format of this family.", {**base, "format": "usir-other-v1"}, {}),
        ("no-format", None, without("format"), {}),
        ("v-true", "true is not 1.", {**base, "v": True}, {}),
        ("v-0", None, {**base, "v": 0}, {}),
        ("no-v", None, without("v"), {}),
        ("no-kid", None, without("kid"), {}),
        ("extra-field", None, {**base, "key_id": "x"}, {}),
        ("no-ciphertext", None, without("ciphertext"), {}),
        ("kid-not-a-string", None, {**base, "kid": list(range(8))}, {}),
        ("nonce-not-a-string", None, {**base, "nonce": list(range(24))}, {}),
        # 4. bad_encoding of the key ID
        ("kid-7-bytes", None, {**base, "kid": ref.b64url(sref.key_id(key)[:7])}, {}),
        ("kid-9-bytes", None, {**base, "kid": ref.b64url(sref.key_id(key) + b"\x00")}, {}),
        ("kid-padded", None, {**base, "kid": base["kid"] + "="}, {}),
        ("kid-trailing-bits", "Not the canonical encoding: an unused bit is set.", kid_trailing, {}),
        # 5. other_record_key: never rewritten with this key
        ("other-key", "Sealed with another record key, for example before a rotation.", sealed_by_other, {}),
        (
            "other-key-for-this-reader",
            "The same record read by a device that holds the other key.",
            base,
            {"key": "other"},
        ),
        (
            "other-key-bad-nonce",
            "The key ID is checked before the nonce: another key's record is never rewritten.",
            {**sealed_by_other, "nonce": ref.b64url(bytes(range(23)))},
            {},
        ),
        # 6. bad_encoding of the nonce and the ciphertext
        ("nonce-23-bytes", None, {**base, "nonce": ref.b64url(bytes(range(23)))}, {}),
        ("nonce-25-bytes", None, {**base, "nonce": ref.b64url(bytes(range(25)))}, {}),
        ("nonce-padded", None, {**base, "nonce": ref.b64url(bytes(range(23))) + "="}, {}),
        ("ciphertext-trailing-bits", "Not the canonical encoding: an unused bit is set.", trailing, {}),
        ("ciphertext-standard-base64", "+ and / of standard base64.", standard_b64, {}),
        ("ciphertext-15-bytes", "Shorter than the tag.", with_ciphertext(raw[:15]), {}),
        ("ciphertext-empty", None, with_ciphertext(b""), {}),
        # 7. bad_tag
        ("changed-ciphertext", None, with_ciphertext(flip(raw, 0)), {}),
        ("changed-tag", None, with_ciphertext(flip(raw, len(raw) - 1)), {}),
        ("truncated", "One byte of plaintext missing.", with_ciphertext(raw[1:]), {}),
        ("other-nonce", "The nonce of another record.", {**base, "nonce": sealed_of["unicode"]["nonce"]}, {}),
        ("other-room", "Moved to another room.", base, {"room_id": other_room}),
        ("other-account", "Read by another account.", base, {"user_id": other_user}),
        ("other-ctx", "Read as another kind of record.", base, {"ctx": other_ctx}),
        (
            "kid-of-the-other-key",
            "The key ID changed to the other key's: the reader with the other key cannot open it either.",
            {**base, "kid": ref.b64url(sref.key_id(other_key))},
            {"key": "other"},
        ),
        # 8. not_canonical
        ("plaintext-empty", None, sealed_plaintext(b"", "sealed empty"), {}),
        (
            "plaintext-whitespace",
            None,
            sealed_plaintext(f'{{"room_id": "{room}"}}'.encode(), "sealed whitespace"),
            {},
        ),
        (
            "plaintext-key-order",
            None,
            sealed_plaintext(f'{{"v":1,"room_id":"{room}"}}'.encode(), "sealed order"),
            {},
        ),
        (
            "plaintext-duplicate-key",
            None,
            sealed_plaintext(f'{{"room_id":"{room}","room_id":"{room}"}}'.encode(), "sealed duplicate"),
            {},
        ),
        (
            "plaintext-float",
            None,
            sealed_plaintext(f'{{"room_id":"{room}","v":1.0}}'.encode(), "sealed float"),
            {},
        ),
        (
            "plaintext-array",
            "Canonical JSON, but not an object.",
            sealed_plaintext(f'["{room}"]'.encode(), "sealed array"),
            {},
        ),
        ("plaintext-not-utf8", None, sealed_plaintext(b'{"room_id":"' + bytes([0xFF]) + b'"}', "sealed utf8"), {}),
        (
            "plaintext-too-deep",
            "129 levels: beyond the limits of canonical JSON.",
            sealed_plaintext(
                ('{"a":' + "[" * 128 + "]" * 128 + ',"room_id":"' + room + '"}').encode(), "sealed deep"
            ),
            {},
        ),
        # 9. room_mismatch
        (
            "plaintext-other-room",
            "Sealed for this room, but the record names another one.",
            sealed_plaintext(ref.canonical_json({"room_id": other_room, "v": 1}), "sealed other room id"),
            {},
        ),
        (
            "plaintext-no-room",
            None,
            sealed_plaintext(ref.canonical_json({"v": 1}), "sealed no room id"),
            {},
        ),
    ]

    open_cases = []
    for case_id, note, sealed, overrides in opens:
        reader = {"key": "record", "ctx": ctx, "user_id": user, "room_id": room, **overrides}
        result = sref.open_record(keys[reader["key"]], reader["ctx"], reader["user_id"], reader["room_id"], sealed)
        case = {"id": case_id}
        if note:
            case["note"] = note
        case.update({"key": reader["key"], "ctx": reader["ctx"], "user_id": reader["user_id"], "room_id": reader["room_id"]})
        case["sealed"] = sealed
        if isinstance(result, dict):
            case["result"] = "valid"
            case["record"] = result
        else:
            case["result"] = result
        open_cases.append(case)

    # Envelopes as JSON text, as account data arrives: opened after a strict parse.
    base_text = json.dumps(base)

    def text_with(old: str, replacement: str) -> str:
        assert base_text.count(old) == 1, old
        return base_text.replace(old, replacement)

    texts: list[tuple[str, str | None, str]] = [
        ("valid-text", "Whitespace and the order of the fields do not matter in the envelope.", base_text),
        (
            "v-float",
            "2.0 is no integer of canonical JSON: malformed, not a newer format.",
            text_with('"v": 1', '"v": 2.0'),
        ),
        ("v-one-float", "1.0 is not 1.", text_with('"v": 1', '"v": 1.0')),
        (
            "v-huge-integer",
            "2^63: beyond the limits of canonical JSON and of a signed 64-bit integer, not a newer format.",
            text_with('"v": 1', f'"v": {2**63}'),
        ),
        (
            "duplicate-v",
            "A parser that keeps the last value would see a newer format, one that keeps the first a valid record.",
            base_text[:-1] + ', "v": 2}',
        ),
        (
            "lone-surrogate",
            "In format: malformed, not a newer format.",
            text_with('"usir-sealed-v1"', '"usir-sealed-v\\ud800"'),
        ),
        ("not-json", None, base_text[:-1]),
        (
            "depth-128",
            "Nested 128 levels deep, the envelope being level 1: within the limits, so a newer format, "
            "which is never rewritten.",
            '{"v": 2, "format": "usir-sealed-v2", "box": ' + "[" * 127 + "]" * 127 + "}",
        ),
        (
            "depth-129",
            "One level more: malformed, which may be rewritten, not a newer format.",
            '{"v": 2, "format": "usir-sealed-v2", "box": ' + "[" * 128 + "]" * 128 + "}",
        ),
    ]
    text_cases = []
    for case_id, note, text in texts:
        result = sref.open_text(key, ctx, user, room, text)
        case = {"id": case_id}
        if note:
            case["note"] = note
        case.update({"key": "record", "ctx": ctx, "user_id": user, "room_id": room, "text": text})
        if isinstance(result, dict):
            case["result"] = "valid"
            case["record"] = result
        else:
            case["result"] = result
        text_cases.append(case)

    return vector_file(
        "sealed/sealed",
        "contracts/formats/sealed-record.md",
        "usir-sealed-v1: the encryption key and key ID derived from each record key (derive), "
        "sealing records with the nonce given (seal), and opening them (open, with the reason "
        "code of the first check that fails). texts holds envelopes as JSON text, opened after "
        "a strict parse: a parse that fails, or a value outside the limits of canonical JSON, "
        "is malformed. keys holds the record keys by name; every case names the key, ctx, "
        "user_id and room_id of the reader. Public test values only.",
        keys={name: ref.b64url(value) for name, value in keys.items()},
        derive=derive,
        seal=seals,
        open=open_cases,
        texts=text_cases,
    )


# ---------------------------------------------------------------------------
# sealed/record-key.json


def sealed_record_key() -> dict[str, Any]:
    # The record key of the other examples, bytes 0 to 31, and one with - and _ in its text.
    key, second_key = bytes(range(32)), _test_bytes("sealed record key 2")
    master, second_master = MASTER.public, OTHER_MASTER.public
    alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"

    def keys_of(got: tuple[bytes, bytes]) -> dict[str, str]:
        return {"record_key_hex": got[0].hex(), "master_key_hex": got[1].hex()}

    def noted(case_id: str, note: str | None) -> dict[str, Any]:
        return {"id": case_id, "note": note} if note else {"id": case_id}

    write = []
    for case_id, record_key, master_key, note in [
        ("the-examples", key, master, "The examples of record-key-secret.schema.json and org.usir.device.record_key."),
        ("another-pair", second_key, second_master, None),
    ]:
        case = noted(case_id, note)
        case.update(keys_of((record_key, master_key)))
        case["secret"] = sref.record_key_secret(record_key, master_key)
        case["message"] = sref.record_key_message(record_key, master_key)
        write.append(case)

    fields = sref.record_key_message(key, master)
    good = sref.record_key_secret(key, master)
    key_text, master_text = fields["record_key"], fields["master_key"]
    second_text = ref.b64url(second_key)
    assert set("-_") & set(second_text) and "/" in master_text, "texts that tell the two alphabets apart"

    def secret(**changes: Any) -> str:
        return _canonical_text({**fields, **changes})

    def without(field: str) -> dict[str, Any]:
        return {name: value for name, value in fields.items() if name != field}

    def trailing(text: str) -> str:
        """An unused bit of the last character set: 32 bytes leave two of them."""
        in_url = text[-1].replace("-", "+").replace("_", "/")
        return text[:-1] + alphabet[alphabet.index(in_url) + 1].replace("+", "-").replace("/", "_")

    def text_with(old: str, replacement: str) -> str:
        assert good.count(old) == 1, old
        return good.replace(old, replacement)

    # (id, text, note)
    texts: list[tuple[str, str, str | None]] = [
        ("canonical", good, None),
        ("not-in-canonical-form", json.dumps(fields, indent=1), "Written as canonical JSON, read in any form."),
        ("escaped-slashes", good.replace("/", "\\/"), "Another way to write the same string."),
        ("of-another-master-key", sref.record_key_secret(second_key, second_master),
         "Reads like any other. Whether its master key is the account's is for the device to tell: one that holds "
         "another counts this as no record key."),
        ("master-key-off-the-curve", secret(master_key=sref.master_key_text(bytes([2]) + bytes(31))),
         "No point of the curve. The master key is only compared, byte by byte."),
        # 1. malformed: not a JSON object within the limits of canonical JSON
        ("the-bare-record-key", key_text, "The value before the master key was added: it counts as none, and is written anew."),
        ("empty-text", "", None),
        ("not-json", good[:-1], None),
        ("trailing-text", good + "x", None),
        ("not-an-object", _canonical_text([fields]), None),
        ("duplicate-record-key", text_with('"record_key":', f'"record_key":"{second_text}","record_key":'),
         "A parser that keeps the last value would see a valid secret."),
        ("duplicate-master-key", text_with('"record_key":', f'"master_key":"{master_text}","record_key":'),
         "The same value twice."),
        ("v-float", text_with('"v":1', '"v":1.0'), None),
        ("version-2-float", text_with('"v":1', '"v":2.0'), "No integer of canonical JSON, so no later version."),
        ("version-out-of-range", text_with('"v":1', '"v":9007199254740992'),
         "Outside the limits of canonical JSON: no later version."),
        ("lone-surrogate", text_with('"v":1', '"v":2,"note":"\\ud800"'), None),
        # 2. unsupported_version
        ("version-2", secret(v=2), None),
        ("version-2-other-fields", _canonical_text({"v": 2, "keys": []}), "A later version, whatever it holds."),
        # 3. malformed: not the fields of this version
        ("version-0", secret(v=0), None),
        ("version-true", secret(v=True), "true is not 1."),
        ("version-a-string", secret(v="2"), None),
        ("missing-v", _canonical_text(without("v")), None),
        ("missing-master-key", _canonical_text(without("master_key")), None),
        ("missing-record-key", _canonical_text(without("record_key")), None),
        ("extra-field", secret(kid="x"), None),
        ("master-key-null", secret(master_key=None), None),
        ("record-key-an-array", secret(record_key=list(key)), None),
        ("extra-field-and-bad-encoding", secret(kid="x", record_key=""), "The fields come before their encodings."),
        # 4. bad_encoding
        ("record-key-empty", secret(record_key=""), None),
        ("record-key-31-bytes", secret(record_key=ref.b64url(key[:31])), None),
        ("record-key-33-bytes", secret(record_key=ref.b64url(key + b"\x20")), None),
        ("record-key-padded", secret(record_key=key_text + "="), None),
        ("record-key-standard-base64", secret(record_key=second_text.replace("-", "+").replace("_", "/")), None),
        ("record-key-trailing-bits", secret(record_key=trailing(key_text)),
         "The unused bits of the last character are not zero."),
        ("master-key-empty", secret(master_key=""), None),
        ("master-key-31-bytes", secret(master_key=sref.master_key_text(master[:31])), None),
        ("master-key-33-bytes", secret(master_key=sref.master_key_text(master + b"\x20")), None),
        ("master-key-padded", secret(master_key=master_text + "="), "Matrix writes public keys without padding."),
        ("master-key-base64url", secret(master_key=ref.b64url(master)), None),
        ("master-key-trailing-bits", secret(master_key=trailing(ref.b64url(master)).replace("-", "+").replace("_", "/")), None),
    ]
    secrets = []
    for case_id, text, note in texts:
        case = noted(case_id, note)
        got = sref.read_record_key_secret(text)
        case.update({"text": text, "result": got if isinstance(got, str) else "valid"})
        if not isinstance(got, str):
            case.update(keys_of(got))
        secrets.append(case)

    recovery_key, iv = hashlib.sha256(b"usir test vector: alice recovery key").digest(), bytes(range(16, 32))
    check = [base64.b64encode(data).decode().rstrip("=") for data in (iv, stref.check_value(recovery_key, iv))]
    used = {"iv": check[0], "mac": check[1], "from": "used", "identity": master_text}

    def remembers(**changes: Any) -> dict[str, Any]:
        return {**fields, "storage_keys": {"v": 1, "keys": [used], **changes}}

    # (id, content, note)
    contents: list[tuple[str, Any, str | None]] = [
        ("handed-over", fields, None),
        ("more-fields", {**fields, "note": "of a later app"}, "Read leniently, as every event."),
        ("of-another-master-key", sref.record_key_message(second_key, second_master),
         "The device compares it with the master key it holds and with the one that signed the sender's device."),
        ("without-the-master-key", without("master_key"), "The message before the master key was added."),
        ("without-the-record-key", without("record_key"), None),
        ("without-v", without("v"), None),
        ("version-2", {**fields, "v": 2}, None),
        ("version-true", {**fields, "v": True}, None),
        ("version-a-string", {**fields, "v": "1"}, None),
        ("master-key-null", {**fields, "master_key": None}, None),
        ("master-key-padded", {**fields, "master_key": master_text + "="}, None),
        ("master-key-base64url", {**fields, "master_key": ref.b64url(master)}, None),
        ("record-key-31-bytes", {**fields, "record_key": ref.b64url(key[:31])}, None),
        ("record-key-padded", {**fields, "record_key": key_text + "="}, None),
        ("record-key-standard-base64", {**fields, "record_key": second_text.replace("-", "+").replace("_", "/")}, None),
        ("empty", {}, None),
        ("not-an-object", [fields], None),
        ("with-what-is-remembered", remembers(),
         "From a phone of a regular account, on which a recovery key was used."),
        ("remembered-by-a-later-version", remembers(v=2, keys="in another way"), "The record key is good all the same."),
        ("remembered-in-an-unknown-way", remembers(keys=[{**used, "from": "heard"}]), "The same."),
        ("remembered-null", {**fields, "storage_keys": None}, "The same."),
        ("remembered-without-the-record-key", {"v": 1, "master_key": master_text, "storage_keys": remembers()["storage_keys"]}, None),
    ]
    messages = []
    for case_id, content, note in contents:
        case = noted(case_id, note)
        got_keys = sref.read_record_key_message(content)
        case.update({"content": content, "result": "ignored" if got_keys is None else "valid"})
        if got_keys is not None:
            case.update(keys_of(got_keys))
        if got_keys is not None and "storage_keys" in content:
            known = stref.read_storage_keys(content["storage_keys"])
            case["remembered"] = {"result": known} if isinstance(known, str) else {"result": "valid", "keys": known}
        messages.append(case)

    return vector_file(
        "sealed/record-key",
        "contracts/formats/sealed-record.md",
        "The record key with the account's cross-signing master key it belongs to. write: the value of the secret "
        "org.usir.record_key and the content of the message org.usir.device.record_key for a pair of keys. secrets: "
        "JSON text of the secret, already decrypted, with the reason code of the first check that fails or, when "
        "valid, the two keys. Any result but valid means there is no such secret, but one with unsupported_version is "
        "not rewritten. messages: contents of the message, valid or ignored. One that has storage_keys, what the "
        "device remembers of recovery keys and passwords, says in remembered how that reads, as in "
        "identity/storage-keys.json: the record key does not depend on it. Whether the master key is the one that "
        "the device holds comes afterwards and is not part of these cases. Public test values only.",
        write=write,
        secrets=secrets,
        messages=messages,
    )


GENERATORS = {
    "identity/mnemonic.json": identity_mnemonic,
    "identity/derive.json": identity_derive,
    "identity/declarations.json": identity_declarations,
    "identity/chain-limit.json": identity_chain_limit,
    "identity/key-login.json": identity_key_login,
    "identity/key-reauth.json": identity_key_reauth,
    "identity/rotation-proof.json": identity_rotation_proof,
    "identity/own-chain.json": identity_own_chain,
    "identity/storage-keys.json": identity_storage_keys,
    "oidc-nonce/reauth.json": oidc_reauth,
    "links/links.json": links_links,
    "sealed/sealed.json": sealed_sealed,
    "sealed/record-key.json": sealed_record_key,
    **backup_vectors.GENERATORS,
    **migration_vectors.GENERATORS,
}
