# SPDX-License-Identifier: AGPL-3.0-only
"""WP4's test vector files: contracts/testvectors/identity/.

generate.py picks up GENERATORS from here. The expected outputs come from
identity_ref.py; the cases are listed below. All seeds are public test values,
never to be used for anything real.
"""

from __future__ import annotations

import copy
import hashlib
from typing import Any

import usir_ref as ref
from generate import vector_file
from wp4 import identity_ref as idref

SPEC = "contracts/formats/identity.md"
T0 = 1797465600000  # 2026-12-17T00:00:00Z
DAY = 86_400_000
SERVER = "hs1.usir.test"
OTHER_SERVER = "hs2.usir.test"
MASTER_KEY = bytes(range(32))
OTHER_MASTER_KEY = bytes(range(32, 64))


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


def _resign(obj: dict[str, Any], key: Key, **changes: Any) -> dict[str, Any]:
    changed = copy.deepcopy(obj)
    changed.update(changes)
    return ref.sign(changed, key.private)


def _changed(obj: dict[str, Any], **changes: Any) -> dict[str, Any]:
    """A copy with fields changed and the old signature kept."""
    changed = copy.deepcopy(obj)
    changed.update(changes)
    return changed


def _without(obj: dict[str, Any], field: str, key: Key) -> dict[str, Any]:
    changed = {k: v for k, v in copy.deepcopy(obj).items() if k != field}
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

    d0 = idref.declaration(ROOT.private, ROOT.public, [], SERVER, MASTER_KEY, T0)
    d1 = idref.declaration(SECOND.private, ROOT.public, [r1], SERVER, MASTER_KEY, T0 + DAY)
    d2 = idref.declaration(THIRD.private, ROOT.public, [r1, r2], SERVER, MASTER_KEY, T0 + 2 * DAY)
    d2_moved = idref.declaration(THIRD.private, ROOT.public, [r1, r2], OTHER_SERVER, MASTER_KEY, T0 + 3 * DAY)

    alice, alice2 = _user(ROOT), _user(ROOT, OTHER_SERVER)
    mallory_claims_alice = ref.sign(
        {
            "v": 1,
            "ctx": idref.DECLARATION_CTX,
            "root_key": MALLORY.b64,
            "current_key": MALLORY.b64,
            "chain": [],
            "user_id": alice,
            "cross_signing_master_key": ref.b64url(OTHER_MASTER_KEY),
            "ts": T0,
        },
        MALLORY.private,
    )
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
        ("chain-repeats-key", idref.declaration(ROOT.private, ROOT.public, [r1, back], SERVER, MASTER_KEY, T0),
         alice, MASTER_KEY, "Rotated back to the root key."),
        ("chain-tampered", _resign(d1, SECOND, chain=[_changed(r1, ts=r1["ts"] + 1)]), alice, MASTER_KEY, None),
        ("chain-signed-by-new-key", _resign(d1, SECOND, chain=[r1_by_new_key]), alice, MASTER_KEY,
         "A rotation statement must be signed by prev_key."),
        ("chain-other-ctx", _resign(d1, SECOND, chain=[r1_other_ctx]), alice, MASTER_KEY, None),
        ("signed-by-root-after-rotation", ref.sign({k: v for k, v in d1.items() if k != "sig"}, ROOT.private),
         alice, MASTER_KEY, "After a rotation only current_key signs."),
        ("master-key-mismatch", d0, alice, OTHER_MASTER_KEY, "The account uses another cross-signing master key."),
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
        "sig": _flip_sig(d1["sig"]),
    }
    for field, value in changes.items():
        expected = alice2 if field == "user_id" else alice
        cases.append((f"changed-{field.replace('_', '-')}", _changed(d1, **{field: value}), expected, MASTER_KEY,
                      f"one-rotation with {field} changed and the signature kept."))

    verify = [_verify_case(*case) for case in cases]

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
        "known for its root ID. Keys derive from the listed seeds as in identity/derive.json.",
        keys=[k.section() for k in (ROOT, SECOND, THIRD, MALLORY, BOB)],
        verify=verify,
        rotations=rotations,
        chain_compare=chain_compare,
    )


def identity_chain_limit() -> dict[str, Any]:
    chain64, last64 = _long_chain(idref.MAX_CHAIN)
    chain65, last65 = _long_chain(idref.MAX_CHAIN + 1)
    d64 = idref.declaration(last64.private, ROOT.public, chain64, SERVER, MASTER_KEY, T0 + 70 * DAY)
    d65 = idref.declaration(last65.private, ROOT.public, chain65, SERVER, MASTER_KEY, T0 + 70 * DAY)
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
    reauth_id = hashlib.sha256(b"usir test vector: reauth id").digest()
    other = hashlib.sha256(b"usir test vector: another challenge").digest()
    login = idref.key_login(ROOT.private, SERVER, challenge, T0)

    def signed(key: Key = ROOT, server: str = SERVER, chal: bytes = challenge, ts: int = T0,
               **extra: Any) -> dict[str, Any]:
        obj = idref.key_login(key.private, server, chal, ts)
        if extra:
            obj = ref.sign({**{k: v for k, v in obj.items() if k != "sig"}, **extra}, key.private)
        return obj

    skew = idref.MAX_SKEW_MS
    # (id, signature, expected challenge, now, note)
    cases: list[tuple[str, Any, bytes, int, str | None]] = [
        ("login", login, challenge, T0, None),
        ("reauth", signed(chal=reauth_id), reauth_id, T0, "A second verification signs its reauth_id the same way."),
        ("ts-limit-past", signed(ts=T0 - skew), challenge, T0, "Exactly 10 minutes off is still accepted."),
        ("ts-limit-future", signed(ts=T0 + skew), challenge, T0, None),
        ("ts-too-old", signed(ts=T0 - skew - 1), challenge, T0, None),
        ("ts-too-new", signed(ts=T0 + skew + 1), challenge, T0, None),
        ("other-server", signed(server=OTHER_SERVER), challenge, T0, None),
        ("other-challenge", signed(chal=other), challenge, T0, None),
        ("wrong-ctx", signed(ctx=idref.DECLARATION_CTX), challenge, T0, None),
        ("extra-field", signed(user_id=_user(ROOT)), challenge, T0, None),
        ("version-2", signed(v=2), challenge, T0, None),
        ("short-challenge", signed(challenge=ref.b64url(challenge[:16])), challenge, T0, None),
        ("other-key", signed(key=MALLORY), challenge, T0, "Signed by another key than the account's current key."),
        ("tampered-ts", _changed(login, ts=T0 + 1), challenge, T0, None),
        ("padded-sig", _changed(login, sig=login["sig"] + "=="), challenge, T0, None),
    ]
    out = []
    for case_id, signature, expected_challenge, now, note in cases:
        case: dict[str, Any] = {"id": case_id}
        if note:
            case["note"] = note
        case.update(
            {
                "signature": signature,
                "public_key": ROOT.b64,
                "server_name": SERVER,
                "challenge": ref.b64url(expected_challenge),
                "now_ms": now,
                "result": idref.verify_key_login(signature, ROOT.public, SERVER, expected_challenge, now),
            }
        )
        out.append(case)
    return vector_file(
        "identity/key-login",
        SPEC,
        "Key-login signatures (usir:key-login:v1) as the server checks them: its own server_name, the "
        "challenge it issued (or the reauth_id of a second verification), ts at most 10 minutes off. "
        "The server answers every rejection with USIR_AUTH_KEY_SIGNATURE_INVALID; the reason codes are "
        "for the tests.",
        key=ROOT.section(),
        cases=out,
    )


GENERATORS = {
    "identity/mnemonic.json": identity_mnemonic,
    "identity/derive.json": identity_derive,
    "identity/declarations.json": identity_declarations,
    "identity/chain-limit.json": identity_chain_limit,
    "identity/key-login.json": identity_key_login,
}
