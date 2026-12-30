# SPDX-License-Identifier: AGPL-3.0-only
"""Independent checks of WP4's C7 test vectors (contracts/testvectors/identity/, links/,
sealed/, backup/, migration/ and oidc-nonce/reauth.json).

tools/testvectors/wp4/identity_ref.py, storage_ref.py, links_ref.py, sealed_ref.py, backup_ref.py and
migration_ref.py produce these vectors with PyNaCl and the standard library. The tests here work them out
another way: HKDF, PBKDF2, Argon2id, Ed25519 and ChaCha20-Poly1305 from `cryptography` (OpenSSL)
with HChaCha20 written out here, BIP-39 from the bit string, the known answers of the
BIP-39 reference implementation, a strict JSON reader built on the hooks of the json
module, a second verifier written from contracts/formats/identity.md, a second link reader
built on urllib.parse and regular expressions from contracts/formats/links.md, a second
reader of sealed records and of the record key written from
contracts/formats/sealed-record.md, a second reader of backup files written from
contracts/formats/backup.md, with Python's tarfile as a third for the tar files, and a
second reader of what two phones say face to face from docs/protocol/wp4-migration.md.
"""

import base64
import hashlib
import hmac
import io
import ipaddress
import json
import re
import struct
import tarfile
import unicodedata
import urllib.parse
from pathlib import Path
from typing import Any

import pytest
from cryptography.exceptions import InvalidSignature, InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.hmac import HMAC
from cryptography.hazmat.primitives.kdf.argon2 import Argon2id
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

ROOT = Path(__file__).resolve().parents[2]
VECTORS = ROOT / "contracts" / "testvectors"

CHECKED_FILES = [
    "backup/body.json",
    "backup/file.json",
    "backup/password.json",
    "backup/tar.json",
    "identity/mnemonic.json",
    "identity/derive.json",
    "identity/declarations.json",
    "identity/chain-limit.json",
    "identity/key-login.json",
    "identity/key-reauth.json",
    "identity/rotation-proof.json",
    "identity/own-chain.json",
    "identity/storage-keys.json",
    "links/links.json",
    "migration/digits.json",
    "migration/files.json",
    "migration/frames.json",
    "migration/hello.json",
    "oidc-nonce/reauth.json",
    "sealed/record-key.json",
    "sealed/sealed.json",
]
SPECS = {
    "backup": "contracts/formats/backup.md",
    "identity": "contracts/formats/identity.md",
    "links": "contracts/formats/links.md",
    "migration": "docs/protocol/wp4-migration.md",
    "oidc-nonce": "contracts/formats/oidc-nonce.md",
    "sealed": "contracts/formats/sealed-record.md",
}

WORDLISTS = {
    "english": ("contracts/formats/bip39/english.txt", "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda"),
    "chinese_simplified": (
        "contracts/formats/bip39/chinese_simplified.txt",
        "5c5942792bd8340cb8b27cd592f1015edf56a8c5b26276ee18a482428e7c5726",
    ),
}

# What the BIP-39 reference implementation (python-mnemonic 0.21) answers.
BIP39_KNOWN = {
    "00000000000000000000000000000000": (
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
        "的 的 的 的 的 的 的 的 的 的 的 在",
    ),
    "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f": (
        "legal winner thank year wave sausage worth useful legal winner thank yellow",
        "枪 疫 霉 尝 俩 闹 饿 贤 枪 疫 霉 卿",
    ),
    "80808080808080808080808080808080": (
        "letter advice cage absurd amount doctor acoustic avoid letter advice cage above",
        "壤 对 据 人 三 谈 我 表 壤 对 据 不",
    ),
    "ffffffffffffffffffffffffffffffff": (
        "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong",
        "歇 歇 歇 歇 歇 歇 歇 歇 歇 歇 歇 逻",
    ),
}


def _load(rel: str) -> dict:
    data = json.loads((VECTORS / rel).read_text(encoding="utf-8"))
    assert data["format"] == "usir-testvectors-v1"
    assert data["spec"] == SPECS[rel.split("/")[0]]
    return data


def _load_schema(rel: str) -> dict:
    return json.loads((ROOT / "contracts" / rel).read_text(encoding="utf-8"))


def _words(language: str) -> list[str]:
    path, _ = WORDLISTS[language]
    return (ROOT / path).read_text(encoding="utf-8").splitlines()


def _b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def _unb64url(text: Any) -> bytes | None:
    """Strict: the URL alphabet only, no padding, and it must encode back to itself."""
    if not isinstance(text, str) or not re.fullmatch(r"[A-Za-z0-9_-]*", text) or len(text) % 4 == 1:
        return None
    data = base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    return data if _b64url(data) == text else None


def _public_key(private_key: bytes) -> bytes:
    key = Ed25519PrivateKey.from_private_bytes(private_key)
    return key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)


def _hkdf(seed: bytes, label: str) -> bytes:
    return HKDF(algorithm=hashes.SHA256(), length=32, salt=None, info=label.encode("ascii")).derive(seed)


def _key_id(public_key: bytes) -> str:
    digest = hashlib.sha256(b"usir:key-id:v1" + public_key).digest()[:20]
    return base64.b32encode(digest).decode("ascii").lower()


def _signed_bytes(obj: dict) -> bytes:
    unsigned = {k: v for k, v in obj.items() if k != "sig"}
    return json.dumps(unsigned, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode("utf-8")


def _signature_ok(obj: dict, public_key: bytes) -> bool:
    sig = _unb64url(obj["sig"])
    if sig is None or len(sig) != 64:
        return False
    try:
        Ed25519PublicKey.from_public_bytes(public_key).verify(sig, _signed_bytes(obj))
    except InvalidSignature:
        return False
    return True


# ---------------------------------------------------------------------------
# Word lists and mnemonics


def test_every_file_here_names_its_spec() -> None:
    for rel in CHECKED_FILES:
        _load(rel)


@pytest.mark.parametrize("language", sorted(WORDLISTS))
def test_word_lists_are_the_bip39_ones(language: str) -> None:
    path, digest = WORDLISTS[language]
    data = (ROOT / path).read_bytes()
    assert hashlib.sha256(data).hexdigest() == digest
    assert b"\r" not in data and data.endswith(b"\n")
    words = data.decode("utf-8").splitlines()
    assert len(words) == len(set(words)) == 2048
    if language == "english":
        assert all(re.fullmatch(r"[a-z]{3,8}", w) for w in words)
        assert len({w[:4] for w in words}) == 2048  # BIP-39: the first four letters tell words apart
    else:
        assert all(len(w) == 1 and unicodedata.category(w) == "Lo" for w in words)


def test_the_vector_file_lists_the_same_word_lists() -> None:
    listed = {w["language"]: (w["file"], w["sha256"]) for w in _load("identity/mnemonic.json")["wordlists"]}
    assert listed == WORDLISTS


def _encode(seed: bytes, language: str) -> str:
    bits = "".join(f"{b:08b}" for b in seed) + f"{hashlib.sha256(seed).digest()[0]:08b}"[:4]
    words = _words(language)
    return " ".join(words[int(bits[i : i + 11], 2)] for i in range(0, 132, 11))


def test_mnemonics_match_the_bip39_reference_implementation() -> None:
    cases = {c["seed_hex"]: c for c in _load("identity/mnemonic.json")["encode"]}
    assert set(BIP39_KNOWN) <= set(cases)
    for seed_hex, (english, chinese) in BIP39_KNOWN.items():
        assert (cases[seed_hex]["english"], cases[seed_hex]["chinese_simplified"]) == (english, chinese)


def test_mnemonics_follow_from_the_bit_string() -> None:
    for case in _load("identity/mnemonic.json")["encode"]:
        seed = bytes.fromhex(case["seed_hex"])
        assert case["english"] == _encode(seed, "english")
        assert case["chinese_simplified"] == _encode(seed, "chinese_simplified")


# Step 1 of reading a typed mnemonic drops these; step 3 splits on White_Space and U+200B.
_INVISIBLE = re.compile("[\u00ad\u200c-\u200f\u202a-\u202e\u2060-\u2064\u2066-\u2069\ufeff]")
_SEPARATORS = re.compile("[\t\n\x0b\x0c\r \x85\xa0\u1680\u2000-\u200b\u2028\u2029\u202f\u205f\u3000]+")


def _read_mnemonic(text: str) -> tuple[str, bytes] | str:
    words: list[str] = []
    for token in _SEPARATORS.split(unicodedata.normalize("NFKC", _INVISIBLE.sub("", text))):
        if not token:
            continue
        words.extend([token.lower()] if all(ord(c) < 128 for c in token) else list(token))
    if len(words) != 12:
        return "wrong_word_count"
    language = "english" if ord(words[0][0]) < 128 else "chinese_simplified"
    index = {w: i for i, w in enumerate(_words(language))}
    if any(w not in index for w in words):
        return "unknown_word"
    bits = "".join(f"{index[w]:011b}" for w in words)
    seed = int(bits[:128], 2).to_bytes(16, "big")
    if bits[128:] != f"{hashlib.sha256(seed).digest()[0]:08b}"[:4]:
        return "bad_checksum"
    return language, seed


def test_typed_mnemonics_read_back() -> None:
    cases = _load("identity/mnemonic.json")["parse"]
    assert {c.get("error") for c in cases} == {None, "wrong_word_count", "unknown_word", "bad_checksum"}
    for case in cases:
        expected = case["error"] if "error" in case else (case["language"], bytes.fromhex(case["seed_hex"]))
        assert _read_mnemonic(case["input"]) == expected, case["id"]


def test_every_invisible_character_and_separator_is_typed_somewhere() -> None:
    typed = "".join(c["input"] for c in _load("identity/mnemonic.json")["parse"] if "error" not in c)
    invisible = {chr(c) for c in range(0x110000) if _INVISIBLE.fullmatch(chr(c))}
    assert len(invisible) == 20
    assert invisible <= set(typed)
    assert {"\u200b", "\u3000", "\u00a0", "\t", "\n"} <= set(typed)


# ---------------------------------------------------------------------------
# Key derivation


def test_derivation_with_openssl() -> None:
    data = _load("identity/derive.json")
    assert data["labels"] == {"identity": "usir:identity:v1", "recovery": "usir:recovery:v1"}
    for case in data["derive"]:
        seed = bytes.fromhex(case["seed_hex"])
        assert case["english"] == _encode(seed, "english")
        assert case["prk_hex"] == hmac.new(bytes(32), seed, hashlib.sha256).hexdigest()
        private_key = _hkdf(seed, "usir:identity:v1")
        assert case["identity_private_key_hex"] == private_key.hex()
        public_key = _public_key(private_key)
        assert case["identity_public_key"] == _b64url(public_key)
        assert case["user_id"] == f"@k{_key_id(public_key)}:hs1.usir.test"
        recovery = _hkdf(seed, "usir:recovery:v1")
        assert case["recovery_hex"] == recovery.hex()
        assert case["recovery_passphrase"] == _b64url(recovery)
        assert re.fullmatch(r"[A-Za-z0-9_-]{43}", case["recovery_passphrase"])


# ---------------------------------------------------------------------------
# JSON text, read strictly a second time: the hooks of the json module
# (signing.md: no duplicate keys, then the limits of canonical JSON).

MAX_SAFE_INTEGER = 2**53 - 1
MAX_DEPTH = 128
NOT_JSON = object()


class _NotAccepted(ValueError):
    pass


def _pairs(pairs: list[tuple[str, Any]]) -> dict:
    if len({k for k, _ in pairs}) != len(pairs):
        raise _NotAccepted("duplicate key")
    return dict(pairs)


def _integer(text: str) -> int:
    if len(text.lstrip("-")) > 16 or abs(int(text)) > MAX_SAFE_INTEGER:
        raise _NotAccepted("integer out of range")
    return int(text)


def _refuse(text: str) -> Any:
    raise _NotAccepted(f"not an integer: {text}")


def _strict_json(text: str) -> Any:
    try:
        return json.loads(text, object_pairs_hook=_pairs, parse_int=_integer, parse_float=_refuse, parse_constant=_refuse)
    except (ValueError, RecursionError):
        return NOT_JSON


def _within_limits(value: Any, level: int = 0) -> bool:
    """Integers only and within ±(2^53−1), no lone surrogates, at most 128 nested containers.

    `level` is how many containers hold `value`; the outermost container is level 1.
    """
    if value is None or isinstance(value, bool):
        return True
    if isinstance(value, int):
        return abs(value) <= MAX_SAFE_INTEGER
    if isinstance(value, str):
        return not any(0xD800 <= ord(c) <= 0xDFFF for c in value)
    if isinstance(value, list):
        return level < MAX_DEPTH and all(_within_limits(v, level + 1) for v in value)
    if isinstance(value, dict):
        return level < MAX_DEPTH and all(_within_limits(k) and _within_limits(v, level + 1) for k, v in value.items())
    return False  # a float


def _depth(value: Any) -> int:
    if isinstance(value, list):
        return 1 + max((_depth(v) for v in value), default=0)
    if isinstance(value, dict):
        return 1 + max((_depth(v) for v in value.values()), default=0)
    return 0


def test_the_strict_reader_refuses_what_signing_md_refuses() -> None:
    nested = lambda n: "[" * n + "]" * n  # noqa: E731
    assert _within_limits(_strict_json(nested(128)))
    assert not _within_limits(_strict_json(nested(129)))
    for text in ['{"a":1,"a":1}', '{"a":{"b":1,"b":2}}', "1.0", "1e3", "NaN", "-Infinity", "9007199254740992", "[1]x", ""]:
        assert _strict_json(text) is NOT_JSON or not _within_limits(_strict_json(text)), text
    assert not _within_limits(_strict_json('"\\ud800"'))
    assert not _within_limits(_strict_json('{"\\udc00":1}'))
    assert _within_limits(_strict_json('["\\ud83d\\ude00", -9007199254740991, 9007199254740991]'))


# ---------------------------------------------------------------------------
# Declarations, rotations and chains: a second verifier

# Server names are in lower case (account-id.md).
_SERVER_NAME = re.compile(r"(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?")
_KEY_USER = re.compile(r"@k([a-z2-7]{32}):(.+)")
ROTATION = ("usir:key-rotation:v1", {"v", "ctx", "prev_key", "new_key", "ts", "sig"})
DECLARATION = (
    "usir:identity-declaration:v1",
    {"v", "ctx", "root_key", "current_key", "chain", "user_id", "cross_signing_master_key", "ts", "master_sig", "sig"},
)
DECLARATION_OPTIONAL = {"ext"}
LOGIN = ("usir:key-login:v1", {"v", "ctx", "server_name", "challenge", "ts", "sig"})
REAUTH = ("usir:key-reauth:v1", {"v", "ctx", "server_name", "reauth_id", "purpose", "ts", "sig"})
PROOF = ("usir:key-rotation-proof:v1", {"v", "ctx", "server_name", "rotation", "ts", "sig"})
TEN_MINUTES_MS = 600_000


def _is_ts(value: Any) -> bool:
    return type(value) is int and 0 <= value < 2**53


def _key(value: Any) -> bytes | None:
    key = _unb64url(value)
    return key if key is not None and len(key) == 32 else None


def _sig_encoded(value: Any) -> bool:
    return isinstance(value, str) and len(value) == 86 and _unb64url(value) is not None


def _is_v1(value: Any) -> bool:
    return type(value) is int and value == 1


def _first_checks(obj: Any, ctx: str) -> str | None:
    """The common first steps: an object within the limits, its ctx, then its version."""
    if not isinstance(obj, dict) or not _within_limits(obj):
        return "malformed"
    if obj.get("ctx") != ctx:
        return "wrong_ctx"
    if type(obj.get("v")) is int and obj["v"] > 1:
        return "unsupported_version"
    return None


def _rotation_well_formed(item: dict) -> bool:
    return (
        set(item) == ROTATION[1]
        and _is_v1(item["v"])
        and isinstance(item["ctx"], str)
        and _key(item["prev_key"]) is not None
        and _key(item["new_key"]) is not None
        and item["prev_key"] != item["new_key"]
        and _is_ts(item["ts"])
        and isinstance(item["sig"], str)
    )


def _check_rotation(item: Any) -> str:
    first = _first_checks(item, ROTATION[0])
    if first is not None:
        return first
    if not _rotation_well_formed(item):
        return "malformed"
    if not _sig_encoded(item["sig"]):
        return "bad_sig_encoding"
    return "valid" if _signature_ok(item, _key(item["prev_key"]) or b"") else "bad_signature"


def _master_sig_ok(decl: dict, public_key: bytes) -> bool:
    """The cross-signing master key's signature: of the declaration without sig and master_sig."""
    sig = _unb64url(decl["master_sig"])
    unsigned = {k: v for k, v in decl.items() if k not in ("sig", "master_sig")}
    message = json.dumps(unsigned, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode("utf-8")
    try:
        Ed25519PublicKey.from_public_bytes(public_key).verify(sig or b"", message)
    except (InvalidSignature, ValueError):
        return False
    return True


def _check_chain_shape(chain: list) -> str | None:
    if len(chain) > 64:
        return "chain_too_long"
    for item in chain:
        if not isinstance(item, dict):
            return "malformed"
        if type(item.get("v")) is int and item["v"] > 1:
            return "unsupported_version"
        if not _rotation_well_formed(item):
            return "malformed"
    return None


def _walk_chain(root_key: str, chain: list[dict]) -> list[str] | str:
    """The keys from the root key on, or the reason code."""
    seen = [root_key]
    for item in chain:
        if item["prev_key"] != seen[-1]:
            return "chain_broken"
        if item["new_key"] in seen:
            return "chain_repeats_key"
        if item["ctx"] != ROTATION[0] or not _sig_encoded(item["sig"]):
            return "chain_bad_signature"
        if not _signature_ok(item, _key(item["prev_key"]) or b""):
            return "chain_bad_signature"
        seen.append(item["new_key"])
    return seen


def _check_declaration(decl: Any, expected_user_id: str, master_key: bytes) -> str:
    first = _first_checks(decl, DECLARATION[0])
    if first is not None:
        return first
    if not DECLARATION[1] <= set(decl) <= DECLARATION[1] | DECLARATION_OPTIONAL:
        return "malformed"
    user = _KEY_USER.fullmatch(decl["user_id"]) if isinstance(decl["user_id"], str) else None
    well_formed = (
        _is_v1(decl["v"])
        and all(_key(decl[f]) is not None for f in ("root_key", "current_key", "cross_signing_master_key"))
        and user is not None
        and _SERVER_NAME.fullmatch(user.group(2)) is not None
        and len(decl["user_id"]) <= 255
        and _is_ts(decl["ts"])
        and isinstance(decl["sig"], str)
        and isinstance(decl["master_sig"], str)
        and isinstance(decl["chain"], list)
        and isinstance(decl.get("ext", {}), dict)
    )
    if not well_formed:
        return "malformed"
    chain_shape = _check_chain_shape(decl["chain"])
    if chain_shape is not None:
        return chain_shape
    if not _sig_encoded(decl["sig"]) or not _sig_encoded(decl["master_sig"]):
        return "bad_sig_encoding"
    if decl["user_id"] != expected_user_id:
        return "user_id_mismatch"
    assert user is not None
    if user.group(1) != _key_id(_key(decl["root_key"]) or b""):
        return "root_key_mismatch"
    seen = _walk_chain(decl["root_key"], decl["chain"])
    if isinstance(seen, str):
        return seen
    if seen[-1] != decl["current_key"]:
        return "chain_broken"
    if not _signature_ok(decl, _key(decl["current_key"]) or b""):
        return "bad_signature"
    if not _master_sig_ok(decl, _key(decl["cross_signing_master_key"]) or b""):
        return "bad_master_sig"
    if _key(decl["cross_signing_master_key"]) != master_key:
        return "master_key_mismatch"
    return "valid"


def _verify_cases() -> list[dict]:
    return _load("identity/declarations.json")["verify"] + _load("identity/chain-limit.json")["verify"]


def _listed_keys() -> list[dict]:
    return (
        _load("identity/declarations.json")["keys"]
        + _load("identity/rotation-proof.json")["keys"]
        + [_load("identity/key-login.json")["key"], _load("identity/key-reauth.json")["key"]]
    )


def test_the_listed_keys_derive_from_their_seeds() -> None:
    for key in _listed_keys():
        seed = bytes.fromhex(key["seed_hex"])
        assert key["seed_hex"] == hashlib.sha256(f"usir test vector: {key['id']}".encode()).hexdigest()[:32]
        assert key["english"] == _encode(seed, "english")
        assert key["public_key"] == _b64url(_public_key(_hkdf(seed, "usir:identity:v1")))


def test_the_master_keys_are_secrets_of_matrix_secret_storage() -> None:
    """A cross-signing master key as secret storage holds it: the 32-byte private key in
    standard base64 without padding (here the SHA-256 of its id), and its public key."""
    master_keys = _load("identity/declarations.json")["master_keys"]
    assert len(master_keys) == 2
    for key in master_keys:
        assert re.fullmatch(r"[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]", key["secret"]), key["id"]
        private = base64.b64decode(key["secret"] + "=", validate=True)
        assert private == hashlib.sha256(f"usir test vector: {key['id']}".encode()).digest()
        public = Ed25519PrivateKey.from_private_bytes(private).public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
        assert key["public_key"] == _b64url(public)


def test_declaration_results_agree_with_a_second_verifier() -> None:
    cases = _verify_cases()
    reasons = {c["result"] for c in cases}
    assert reasons == {
        "valid",
        "malformed",
        "wrong_ctx",
        "unsupported_version",
        "chain_too_long",
        "bad_sig_encoding",
        "user_id_mismatch",
        "root_key_mismatch",
        "chain_broken",
        "chain_repeats_key",
        "chain_bad_signature",
        "bad_signature",
        "bad_master_sig",
        "master_key_mismatch",
    }
    for case in cases:
        master = _unb64url(case["actual_master_key"])
        assert master is not None
        assert _check_declaration(case["declaration"], case["expected_user_id"], master) == case["result"], case["id"]


def test_declaration_texts_agree_with_a_second_verifier() -> None:
    cases = {c["id"]: c for c in _load("identity/declarations.json")["texts"]}
    for case in cases.values():
        master = _unb64url(case["actual_master_key"])
        assert master is not None
        result = _check_declaration(_strict_json(case["text"]), case["expected_user_id"], master)
        assert result == case["result"], case["id"]
    # A duplicate key inside a chain's rotation statement: the last value alone is the valid declaration.
    assert json.loads(cases["duplicate-in-chain"]["text"]) == json.loads(cases["one-rotation-text"]["text"])
    assert (cases["one-rotation-text"]["result"], cases["duplicate-in-chain"]["result"]) == ("valid", "malformed")
    # The two cases on the depth limit: the same declaration, ext nested to 128 and 129 levels.
    assert [_depth(json.loads(cases[i]["text"])) for i in ("depth-128", "depth-129")] == [128, 129]
    assert (cases["depth-128"]["result"], cases["depth-129"]["result"]) == ("valid", "malformed")


def test_valid_declarations_are_signed_by_their_current_key() -> None:
    for case in _verify_cases():
        if case["result"] == "valid":
            decl = case["declaration"]
            assert _signature_ok(decl, _key(decl["current_key"]) or b"")
            assert all(_signature_ok(item, _key(item["prev_key"]) or b"") for item in decl["chain"])


def test_rotation_statements_are_dated_to_the_day() -> None:
    """identity.md: a rotation statement's ts is midnight UTC of the day it was made."""
    valid = [case["declaration"]["chain"] for case in _verify_cases() if case["result"] == "valid"]
    valid += [[case["statement"]] for case in _load("identity/declarations.json")["rotations"] if case["result"] == "valid"]
    valid += [[c["proof"]["rotation"]] for c in _load("identity/rotation-proof.json")["cases"] if c["result"] == "valid"]
    assert all(item["ts"] % 86_400_000 == 0 for chain in valid for item in chain)


def test_every_field_of_a_declaration_is_covered() -> None:
    cases = {c["id"]: c for c in _load("identity/declarations.json")["verify"]}
    base = cases["one-rotation"]["declaration"]
    assert cases["one-rotation"]["result"] == "valid"
    for field in DECLARATION[1]:
        case = cases[f"changed-{field.replace('_', '-')}"]
        changed = case["declaration"]
        assert set(changed) == set(base)
        assert [f for f in base if base[f] != changed[f]] == [field]
        assert case["result"] != "valid"


def test_chain_limit_cases_sit_on_the_limit() -> None:
    cases = {c["id"]: c for c in _load("identity/chain-limit.json")["verify"]}
    assert len(cases["chain-64"]["declaration"]["chain"]) == 64
    assert len(cases["chain-65"]["declaration"]["chain"]) == 65
    assert (cases["chain-64"]["result"], cases["chain-65"]["result"]) == ("valid", "chain_too_long")


def test_rotation_statements_agree_with_a_second_verifier() -> None:
    reasons = set()
    for case in _load("identity/declarations.json")["rotations"]:
        assert _check_rotation(case["statement"]) == case["result"], case["id"]
        reasons.add(case["result"])
    assert reasons == {"valid", "malformed", "wrong_ctx", "unsupported_version", "bad_sig_encoding", "bad_signature"}


_BACKUP_KEY = re.compile(r"[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=?")


def _check_own_chain(chain: list, user_id: str, current_key: str) -> list[str] | str:
    """Steps 4 to 7: the keys from the root key on, or the reason code."""
    shape = _check_chain_shape(chain)
    if shape is not None:
        return shape
    user = _KEY_USER.fullmatch(user_id)
    assert user is not None
    if _key_id(_key(chain[0]["prev_key"]) or b"") != user.group(1):
        return "root_key_mismatch"
    seen = _walk_chain(chain[0]["prev_key"], chain)
    if isinstance(seen, str):
        return seen
    return seen if seen[-1] == current_key else "chain_broken"


def _check_secret(text: str, user_id: str, current_key: str, backups: bool) -> tuple[list[str], list[tuple[str, bytes]]] | str:
    """The keys and the old backups that the text of a secret gives, or the reason code."""
    secret = _strict_json(text)
    if not isinstance(secret, dict) or not _within_limits(secret):
        return "malformed"
    if type(secret.get("v")) is int and secret["v"] > 1:
        return "unsupported_version"
    if set(secret) != ({"v", "chain", "backups"} if backups else {"v", "chain"}) or not _is_v1(secret["v"]):
        return "malformed"
    if not isinstance(secret["chain"], list) or len(secret["chain"]) == 0:
        return "malformed"
    old = secret.get("backups", [])
    if not isinstance(old, list) or len(old) > 8:
        return "malformed"
    for item in old:
        if not isinstance(item, dict) or set(item) != {"version", "key"}:
            return "malformed"
        if not isinstance(item["version"], str) or item["version"] == "":
            return "malformed"
        if not isinstance(item["key"], str) or _BACKUP_KEY.fullmatch(item["key"]) is None:
            return "malformed"
    keys = _check_own_chain(secret["chain"], user_id, current_key)
    if isinstance(keys, str):
        return keys
    return keys, [(item["version"], base64.b64decode(item["key"].rstrip("=") + "=")) for item in old]


def test_own_chains_agree_with_a_second_reader() -> None:
    data = _load("identity/own-chain.json")
    private_keys = {hashlib.sha256(f"usir test vector: alice key backup {n}".encode()).hexdigest() for n in range(1, 10)}
    for section, with_backups in (("identity_chain", False), ("key_rotation", True)):
        for case in data[section]:
            got = _check_secret(case["text"], case["user_id"], case["current_key"], with_backups)
            if isinstance(got, str):
                assert got == case["result"], (section, case["id"])
                assert "keys" not in case and "backups" not in case, (section, case["id"])
                continue
            keys, backups = got
            assert (case["result"], case["keys"]) == ("valid", keys), (section, case["id"])
            if with_backups:
                assert case["backups"] == [{"version": v, "private_key_hex": k.hex()} for v, k in backups], case["id"]
                assert {b["private_key_hex"] for b in case["backups"]} <= private_keys, case["id"]
    # Every reason of the order of checks has a case in each secret that can give it.
    reasons = {"valid", "malformed", "unsupported_version", "chain_too_long", "root_key_mismatch",
               "chain_broken", "chain_repeats_key", "chain_bad_signature"}
    assert {c["result"] for c in data["identity_chain"]} == reasons
    assert {c["result"] for c in data["key_rotation"]} == reasons - {"chain_repeats_key"}


def test_own_chains_in_declarations_agree_with_a_second_reader() -> None:
    """The checks of a contact, but for the master key, and the device's own current key at the end."""
    for case in _load("identity/own-chain.json")["declarations"]:
        decl = case["declaration"]
        result = _check_declaration(decl, case["user_id"], _key(decl["cross_signing_master_key"]) or b"")
        if result == "bad_master_sig":
            result = "valid"
        if result == "valid" and decl["current_key"] != case["current_key"]:
            result = "chain_broken"
        assert result == case["result"], case["id"]
        if result == "valid":
            assert case["keys"] == [decl["root_key"], *(item["new_key"] for item in decl["chain"])], case["id"]


def _compare(known: list[str] | None, seen: list[str]) -> str:
    if known is None:
        return "new"
    common = 0
    while common < min(len(known), len(seen)) and known[common] == seen[common]:
        common += 1
    if common == len(known) == len(seen):
        return "same"
    if common == len(known):
        return "extended"
    if common == len(seen):
        return "shorter"
    return "forked"


def test_chain_comparisons() -> None:
    cases = _load("identity/declarations.json")["chain_compare"]
    assert {c["result"] for c in cases} == {"new", "same", "extended", "shorter", "forked"}
    for case in cases:
        assert _compare(case["known"], case["seen"]) == case["result"], case["id"]


# ---------------------------------------------------------------------------
# Proofs of possession of a new key


def _check_proof(proof: Any, server_name: str, current_key: bytes, now_ms: int) -> str:
    first = _first_checks(proof, PROOF[0])
    if first is not None:
        return first
    if (
        set(proof) != PROOF[1]
        or not _is_v1(proof["v"])
        or not isinstance(proof["server_name"], str)
        or not isinstance(proof["rotation"], dict)
        or not _is_ts(proof["ts"])
        or not isinstance(proof["sig"], str)
    ):
        return "malformed"
    if _check_rotation(proof["rotation"]) != "valid":
        return "bad_rotation"
    if not _sig_encoded(proof["sig"]):
        return "bad_sig_encoding"
    if not _signature_ok(proof, _key(proof["rotation"]["new_key"]) or b""):
        return "bad_signature"
    if proof["server_name"] != server_name:
        return "wrong_server"
    if _key(proof["rotation"]["prev_key"]) != current_key:
        return "wrong_prev_key"
    if abs(proof["ts"] - now_ms) > TEN_MINUTES_MS:
        return "ts_out_of_range"
    return "valid"


def test_rotation_proofs_agree_with_a_second_verifier() -> None:
    data = _load("identity/rotation-proof.json")
    reasons = set()
    for case in data["cases"]:
        current_key = _key(case["current_key"])
        assert current_key is not None
        result = _check_proof(case["proof"], case["server_name"], current_key, case["now_ms"])
        assert result == case["result"], case["id"]
        reasons.add(result)
    texts = {c["id"]: c for c in data["texts"]}
    for case in texts.values():
        current_key = _key(case["current_key"])
        assert current_key is not None
        result = _check_proof(_strict_json(case["text"]), case["server_name"], current_key, case["now_ms"])
        assert result == case["result"], case["id"]
    # A duplicate key inside the rotation statement: the last value alone would make a valid proof.
    lenient = json.loads(texts["duplicate-in-rotation"]["text"])
    assert lenient == json.loads(texts["valid-text"]["text"])
    assert texts["duplicate-in-rotation"]["result"] == "malformed"
    assert reasons == {
        "valid",
        "malformed",
        "wrong_ctx",
        "unsupported_version",
        "bad_rotation",
        "bad_sig_encoding",
        "bad_signature",
        "wrong_server",
        "wrong_prev_key",
        "ts_out_of_range",
    }


# ---------------------------------------------------------------------------
# Key-login and second-verification signatures


def _check_login(sig: Any, public_key: bytes, server_name: str, challenge: bytes, now_ms: int) -> str:
    first = _first_checks(sig, LOGIN[0])
    if first is not None:
        return first
    signed_challenge = _unb64url(sig.get("challenge"))
    if (
        set(sig) != LOGIN[1]
        or not _is_v1(sig["v"])
        or not isinstance(sig["server_name"], str)
        or signed_challenge is None
        or len(signed_challenge) != 32
        or not _is_ts(sig["ts"])
        or not isinstance(sig["sig"], str)
    ):
        return "malformed"
    if not _sig_encoded(sig["sig"]):
        return "bad_sig_encoding"
    if not _signature_ok(sig, public_key):
        return "bad_signature"
    if sig["server_name"] != server_name:
        return "wrong_server"
    if signed_challenge != challenge:
        return "wrong_challenge"
    if abs(sig["ts"] - now_ms) > TEN_MINUTES_MS:
        return "ts_out_of_range"
    return "valid"


def _check_reauth(sig: Any, public_key: bytes, server_name: str, reauth_id: bytes, purpose: str, now_ms: int) -> str:
    first = _first_checks(sig, REAUTH[0])
    if first is not None:
        return first
    signed_id = _unb64url(sig.get("reauth_id"))
    if (
        set(sig) != REAUTH[1]
        or not _is_v1(sig["v"])
        or not isinstance(sig["server_name"], str)
        or signed_id is None
        or len(signed_id) != 32
        or not isinstance(sig["purpose"], str)
        or not _is_ts(sig["ts"])
        or not isinstance(sig["sig"], str)
    ):
        return "malformed"
    if not _sig_encoded(sig["sig"]):
        return "bad_sig_encoding"
    if not _signature_ok(sig, public_key):
        return "bad_signature"
    if sig["server_name"] != server_name:
        return "wrong_server"
    if signed_id != reauth_id:
        return "wrong_reauth_id"
    if sig["purpose"] != purpose:
        return "wrong_purpose"
    if abs(sig["ts"] - now_ms) > TEN_MINUTES_MS:
        return "ts_out_of_range"
    return "valid"


def _login_result(case: dict, signature: Any) -> str:
    public_key, challenge = _key(case["public_key"]), _unb64url(case["challenge"])
    assert public_key is not None and challenge is not None
    return _check_login(signature, public_key, case["server_name"], challenge, case["now_ms"])


def _reauth_result(case: dict, signature: Any) -> str:
    public_key, reauth_id = _key(case["public_key"]), _unb64url(case["reauth_id"])
    assert public_key is not None and reauth_id is not None and len(reauth_id) == 32
    return _check_reauth(signature, public_key, case["server_name"], reauth_id, case["purpose"], case["now_ms"])


def test_key_login_results_agree_with_a_second_verifier() -> None:
    data = _load("identity/key-login.json")
    reasons = set()
    for case in data["cases"]:
        result = _login_result(case, case["signature"])
        assert result == case["result"], case["id"]
        reasons.add(result)
    for case in data["texts"]:
        assert _login_result(case, _strict_json(case["text"])) == case["result"], case["id"]
    assert reasons == {
        "valid",
        "malformed",
        "wrong_ctx",
        "unsupported_version",
        "bad_sig_encoding",
        "bad_signature",
        "wrong_server",
        "wrong_challenge",
        "ts_out_of_range",
    }


def test_key_reauth_results_agree_with_a_second_verifier() -> None:
    data = _load("identity/key-reauth.json")
    reasons = set()
    for case in data["cases"]:
        result = _reauth_result(case, case["signature"])
        assert result == case["result"], case["id"]
        reasons.add(result)
    for case in data["texts"]:
        assert _reauth_result(case, _strict_json(case["text"])) == case["result"], case["id"]
    assert reasons == {
        "valid",
        "malformed",
        "wrong_ctx",
        "unsupported_version",
        "bad_sig_encoding",
        "bad_signature",
        "wrong_server",
        "wrong_reauth_id",
        "wrong_purpose",
        "ts_out_of_range",
    }
    assert {c["purpose"] for c in data["cases"] if c["result"] == "valid"} == {"matrix_uia", "deactivate"}


def test_logins_and_second_verifications_do_not_pass_for_each_other() -> None:
    """A valid signature of either kind, checked as the other kind, fails on its ctx."""
    login = _load("identity/key-login.json")["cases"]
    reauth = _load("identity/key-reauth.json")["cases"]
    for case in reauth:
        if case["result"] == "valid":
            assert _login_result(login[0], case["signature"]) == "wrong_ctx"
    for case in login:
        if case["result"] == "valid":
            assert _reauth_result(reauth[0], case["signature"]) == "wrong_ctx"


# ---------------------------------------------------------------------------
# The nonce of a second verification with Google or Apple (oidc-nonce.md)


def test_oidc_reauth_nonces() -> None:
    label = b"usir:oidc-reauth:v1"
    assert len(label) == 19
    cases = _load("oidc-nonce/reauth.json")["cases"]
    assert len({c["reauth_id"] for c in cases}) == 3 and len({c["server_name"] for c in cases}) == 3
    for case in cases:
        reauth_id = _unb64url(case["reauth_id"])
        assert reauth_id is not None and len(reauth_id) == 32
        server_name = case["server_name"].encode("utf-8")
        preimage = label + reauth_id + server_name
        assert case["preimage_hex"] == preimage.hex()
        digest = hashlib.sha256(preimage).digest()
        assert case["sha256_hex"] == digest.hex()
        assert case["nonce"] == _b64url(digest)
        login_nonce = _b64url(hashlib.sha256(b"usir:oidc-nonce:v1" + reauth_id + server_name).digest())
        assert case["login_nonce"] == login_nonce != case["nonce"]
        assert _SERVER_NAME.fullmatch(case["server_name"]) is not None, case["id"]


def test_oidc_nonces_only_for_server_names_in_lower_case() -> None:
    refused = _load("oidc-nonce/reauth.json")["refused"]
    assert len(refused) >= 4 and {c["error"] for c in refused} == {"invalid_server_name"}
    for case in refused:
        assert _SERVER_NAME.fullmatch(case["server_name"]) is None, case["id"]
        assert _unb64url(case["reauth_id"]) == bytes(32), case["id"]


# ---------------------------------------------------------------------------
# identity/storage-keys.json, against the Matrix specification and the schema

_BASE58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def _secret_storage_key(case: dict[str, Any]) -> bytes | None:
    """The key that the user's recovery key is, or their password is made into for case["key"]."""
    if "password" in case:
        derivation = case["key"].get("passphrase")
        if derivation is None or derivation["iterations"] > 1_000_000:
            return None
        salt = derivation["salt"].encode()
        kdf = PBKDF2HMAC(algorithm=hashes.SHA512(), length=32, salt=salt, iterations=derivation["iterations"])
        return kdf.derive(case["password"].encode())
    number = 0
    for letter in case["recovery_key"].replace(" ", ""):
        number = number * 58 + _BASE58.index(letter)
    raw, parity = number.to_bytes(35, "big"), 0
    for byte in raw:
        parity ^= byte
    assert raw[:2] == bytes([0x8B, 0x01]) and parity == 0, case["id"]
    return raw[2:34]


def test_what_opens_a_key_agrees_with_the_matrix_specification() -> None:
    cases = _load("identity/storage-keys.json")["opens"]
    for case in cases:
        iv, mac = (base64.b64decode(case["key"][name] + "==") for name in ("iv", "mac"))
        assert (len(iv), len(mac)) == (16, 32), case["id"]
        opens = False
        if (key := _secret_storage_key(case)) is not None:
            keys = HKDF(algorithm=hashes.SHA256(), length=64, salt=bytes(32), info=b"").derive(key)
            encryptor = Cipher(algorithms.AES(keys[:32]), modes.CTR(iv)).encryptor()
            check = HMAC(keys[32:], hashes.SHA256())
            check.update(encryptor.update(bytes(32)) + encryptor.finalize())
            opens = check.finalize() == mac
        assert opens == case["opens"], case["id"]
    assert {case["opens"] for case in cases} == {True, False}


def _read_storage_keys(known: Any) -> dict[str, Any]:
    """How the schema reads them: the result and, when valid, the keys, as a case has them."""
    schema = _load_schema("formats/storage-keys-secret.schema.json")
    validator = _schema_validator("formats/storage-keys-secret.schema.json")
    version = known.get("v") if isinstance(known, dict) else None
    if type(version) is int and version > 1:
        return {"result": "unsupported_version"}
    if known is NOT_JSON or not validator.is_valid(known):
        return {"result": "malformed"}
    fields = schema["properties"]["keys"]["items"]["properties"].keys()
    return {"result": "valid", "keys": [{name: key[name] for name in key.keys() & fields} for key in known["keys"]]}


def test_storage_keys_secrets_agree_with_their_schema() -> None:
    cases = _load("identity/storage-keys.json")["secret"]
    for case in cases:
        read = _read_storage_keys(_strict_json(case["text"]))
        assert read == {name: case[name] for name in ("result", "keys") if name in case}, case["id"]
    schema = _load_schema("formats/storage-keys-secret.schema.json")
    assert schema["examples"] == [json.loads(cases[0]["text"])]
    assert {case["result"] for case in cases} == {"valid", "malformed", "unsupported_version"}


# ---------------------------------------------------------------------------
# The JSON Schemas in contracts/formats/ say the same about the shape

# The results about the shape of an object, which a schema can see.
SHAPE_RESULTS = {"malformed", "wrong_ctx", "unsupported_version", "bad_sig_encoding", "chain_too_long"}
# What a JSON Schema cannot say: that the two keys of a rotation statement differ.
SCHEMA_BLIND = {
    ("formats/key-rotation.schema.json", "same-key"),
    ("formats/identity-chain-secret.schema.json", "statement-same-key"),
}


def _schema_validator(rel: str) -> Any:
    from jsonschema import Draft202012Validator
    from referencing import Registry, Resource

    contracts = ROOT / "contracts"
    docs = {p.resolve().as_uri(): json.loads(p.read_text(encoding="utf-8")) for p in contracts.rglob("*.schema.json")}
    registry: Registry = Registry().with_resources((uri, Resource.from_contents(doc)) for uri, doc in docs.items())
    return Draft202012Validator({"$ref": (contracts / rel).resolve().as_uri()}, registry=registry)


def _schema_cases() -> list[tuple[str, str, Any, str]]:
    declarations = _load("identity/declarations.json")
    verify = declarations["verify"] + _load("identity/chain-limit.json")["verify"]
    return (
        [("formats/identity-declaration.schema.json", c["id"], c["declaration"], c["result"]) for c in verify]
        + [("formats/key-rotation.schema.json", c["id"], c["statement"], c["result"]) for c in declarations["rotations"]]
        + [("formats/key-login.schema.json", c["id"], c["signature"], c["result"]) for c in _load("identity/key-login.json")["cases"]]
        + [("formats/key-reauth.schema.json", c["id"], c["signature"], c["result"]) for c in _load("identity/key-reauth.json")["cases"]]
        + [("formats/key-rotation-proof.schema.json", c["id"], c["proof"], c["result"]) for c in _load("identity/rotation-proof.json")["cases"]]
        + [
            (f"formats/{schema}.schema.json", c["id"], secret, c["result"])
            for section, schema in (("identity_chain", "identity-chain-secret"), ("key_rotation", "key-rotation-secret"))
            for c in _load("identity/own-chain.json")[section]
            if (secret := _strict_json(c["text"])) is not NOT_JSON
        ]
    )


def test_the_schemas_agree_with_the_order_of_checks() -> None:
    """What passes the checks passes the schema, and what fails on its shape fails the schema.

    The schema may also reject an object that fails a later check: a chain item with
    another ctx fails the schema of a rotation statement, and the checks call it
    chain_bad_signature.
    """
    validators: dict[str, Any] = {}
    for rel, case_id, obj, result in _schema_cases():
        validator = validators.setdefault(rel, _schema_validator(rel))
        if result == "valid":
            assert validator.is_valid(obj), (rel, case_id)
        elif result in SHAPE_RESULTS and (rel, case_id) not in SCHEMA_BLIND:
            assert not validator.is_valid(obj), (rel, case_id, result)
        elif (rel, case_id) in SCHEMA_BLIND:
            assert validator.is_valid(obj), (rel, case_id)
    assert len(validators) == 7


def test_the_schema_examples_are_valid_vectors() -> None:
    """The example of each new schema is a valid case of its vector file, so it stays signed."""
    reauth = [c["signature"] for c in _load("identity/key-reauth.json")["cases"] if c["result"] == "valid"]
    proofs = [c["proof"] for c in _load("identity/rotation-proof.json")["cases"] if c["result"] == "valid"]
    own = _load("identity/own-chain.json")
    chains = [json.loads(c["text"]) for c in own["identity_chain"] if c["result"] == "valid"]
    transitions = [json.loads(c["text"]) for c in own["key_rotation"] if c["result"] == "valid"]
    for rel, valid in (
        ("formats/key-reauth.schema.json", reauth),
        ("formats/key-rotation-proof.schema.json", proofs),
        ("formats/identity-chain-secret.schema.json", chains),
        ("formats/key-rotation-secret.schema.json", transitions),
    ):
        examples = json.loads((ROOT / "contracts" / rel).read_text(encoding="utf-8"))["examples"]
        assert examples and all(example in valid for example in examples), rel


def test_the_declaration_examples_pass_every_check() -> None:
    """The declarations in the schema examples pass the second verifier, master_sig included.

    tools/tests/test_examples.py checks their sig and chain; this also checks master_sig
    with the declared cross-signing master key (RFC 8032 TEST 3 in the examples).
    """
    examples = _load_schema("formats/identity-declaration.schema.json")["examples"]
    examples += _load_schema("events/identity/field.org.usir.identity.schema.json")["examples"]
    examples += [e["declaration"] for e in _load_schema("events/identity/org.usir.identity.rotated.schema.json")["examples"]]
    assert len(examples) == 4
    for decl in examples:
        master = _unb64url(decl["cross_signing_master_key"])
        assert master is not None
        assert _check_declaration(decl, decl["user_id"], master) == "valid", decl["sig"]
        assert _check_declaration(dict(decl, master_sig=decl["sig"]), decl["user_id"], master) == "bad_signature"


# ---------------------------------------------------------------------------
# Links (contracts/formats/links.md), read a second way: a regex for the parts of
# the link, urllib.parse for percent-decoding and the form of the login callback.

_URL_RE = re.compile(r"(?P<scheme>[^:/?#]*)://(?P<rest>[^?#]*)(?:\?[^#]*)?(?:#(?P<fragment>.*))?", re.DOTALL)
_RAW_FRAGMENT_RE = re.compile(r"(?:[A-Za-z0-9\-._~!$&'()*+,;=:@/?]|%[0-9A-Fa-f]{2})*")
# Server names in lower case only (account-id.md).
_USER_ID_RE = re.compile(r"@[a-z0-9._=/+-]+:(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?")
# A key identity (account-id.md): its user link carries the current key as a third segment.
_KEY_IDENTITY_RE = re.compile(r"@k[a-z2-7]{32}:.*", re.DOTALL)
_SERVER_NAME_RE = re.compile(r"(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?")
# What a migration code's addresses may not be (usir_types::transport::local_address_allowed).
_FORBIDDEN_NETWORKS = [
    ipaddress.ip_network(n)
    for n in ("0.0.0.0/32", "127.0.0.0/8", "224.0.0.0/4", "255.255.255.255/32",
              "::/128", "::1/128", "ff00::/8", "fe80::/10", "::ffff:0:0/96")
]
_LINK_WHITESPACE = re.compile(r"^[\t\n\f\r ]+|[\t\n\f\r ]+$")
_SPACE_ID_RE = re.compile(r"![A-Za-z0-9_-]{43}")
_DEVICE_ID_RE = re.compile(r"[A-Z2-7]{16}")
_JWT_RE = re.compile(r"(?:[A-Za-z0-9_-]+\.){2}[A-Za-z0-9_-]+")
_OAUTH_ERROR_RE = re.compile(r"[ !#-\[\]-~]{1,128}")


def _ascii_lower(text: str) -> str:
    return "".join(chr(ord(c) + 32) if "A" <= c <= "Z" else c for c in text)


def _link_kind(link: str, domain: str, scheme: str) -> tuple[str, str | None] | None:
    match = _URL_RE.match(link)
    if match is None:
        return None
    rest = match["rest"]
    if _ascii_lower(match["scheme"]) == "https":
        host, slash, path = rest.partition("/")
        kinds = {"u": "user", "c": "community", "oidc": "oidc"}
        if _ascii_lower(host) != _ascii_lower(domain) or not slash or path not in kinds:
            return None
        return kinds[path], match["fragment"]
    if _ascii_lower(match["scheme"]) == _ascii_lower(scheme):
        kinds = {"u": "user", "c": "community", "m": "migration", "oidc": "oidc"}
        if _ascii_lower(rest) not in kinds:
            return None
        return kinds[_ascii_lower(rest)], match["fragment"]
    return None


def _unquote(segment: str) -> str | None:
    if _RAW_FRAGMENT_RE.fullmatch(segment) is None:
        return None
    try:
        return urllib.parse.unquote_to_bytes(segment).decode("utf-8")
    except UnicodeDecodeError:
        return None


def _user_id_ok(text: str) -> bool:
    return len(text) <= 255 and _USER_ID_RE.fullmatch(text) is not None


def _key_ok(text: str, size: int = 32) -> bool:
    data = _unb64url(text)
    return data is not None and len(data) == size


def _addresses(text: str) -> list[dict[str, Any]] | None:
    data = _unb64url(text)
    if data is None:
        return None
    out: list[dict[str, Any]] = []
    rest = data
    while rest:
        size = {4: 4, 6: 16}.get(rest[0])
        if size is None or len(rest) < 3 + size:
            return None
        address = ipaddress.ip_address(rest[1 : 1 + size])
        port = int.from_bytes(rest[1 + size : 3 + size], "big")
        rest = rest[3 + size :]
        if port == 0 or any(address.version == n.version and address in n for n in _FORBIDDEN_NETWORKS):
            return None
        entry = {"ip": str(address), "port": port}
        if entry in out:
            return None
        out.append(entry)
    return out if 1 <= len(out) <= 4 else None


def _read_oidc(fragment: str) -> tuple[str, dict[str, Any]] | str:
    if _RAW_FRAGMENT_RE.fullmatch(fragment) is None:
        return "malformed"
    try:
        items = urllib.parse.parse_qsl(fragment, keep_blank_values=True, errors="strict")
    except UnicodeDecodeError:
        return "malformed"
    wanted = [(name, value) for name, value in items if name in ("state", "id_token", "error")]
    fields = dict(wanted)
    if len(fields) != len(wanted) or not _key_ok(fields.get("state", "")):
        return "malformed"
    if ("id_token" in fields) == ("error" in fields):
        return "malformed"
    if "error" in fields:
        return ("oidc", fields) if _OAUTH_ERROR_RE.fullmatch(fields["error"]) else "malformed"
    return ("oidc", fields) if _JWT_RE.fullmatch(fields["id_token"]) else "malformed"


def _read_link(link: str, domain: str, scheme: str) -> tuple[str, dict[str, Any]] | str:
    link = _LINK_WHITESPACE.sub("", link)
    if len(link.encode("utf-8")) > 8192:
        return "too_long"
    found = _link_kind(link, domain, scheme)
    if found is None:
        return "not_a_usir_link"
    kind, fragment = found
    if not fragment:
        return "malformed"
    if kind == "oidc":
        return _read_oidc(fragment)
    raw = fragment.split("/")
    if kind == "migration":
        version = _unquote(raw[0])
        if version is None or not re.fullmatch(r"0|[1-9][0-9]{0,8}", version):
            return "malformed"
        if version != "1":
            return "unsupported_version"
    parts = [_unquote(s) for s in raw]
    if None in parts:
        return "malformed"
    if kind == "user" and parts and _user_id_ok(parts[0]):
        key_identity = _KEY_IDENTITY_RE.fullmatch(parts[0]) is not None
        if len(parts) == (3 if key_identity else 2) and all(_key_ok(p) for p in parts[1:]):
            fields = {"user_id": parts[0], "master_key": parts[1]}
            if key_identity:
                fields["current_key"] = parts[2]
            return "user", fields
    if kind == "community" and len(parts) == 2:
        if len(parts[0]) <= 255 and _SERVER_NAME_RE.fullmatch(parts[0]) and _SPACE_ID_RE.fullmatch(parts[1]):
            return "community", {"server_name": parts[0], "space_id": parts[1]}
    if kind == "migration" and len(parts) == 6:
        _, user_id, device_id, public_key, key, addresses = parts
        entries = _addresses(addresses)
        public_ok = _key_ok(public_key) and _unb64url(public_key) != bytes(32)
        if _user_id_ok(user_id) and _DEVICE_ID_RE.fullmatch(device_id) and public_ok and _key_ok(key) and entries:
            return "migration", {"version": 1, "user_id": user_id, "device_id": device_id,
                                 "public_key": public_key, "key": key, "addresses": entries}
    return "malformed"


def _quote(text: str) -> str:
    return urllib.parse.quote(text, safe="@:!")


def test_link_results_agree_with_a_second_reader() -> None:
    data = _load("links/links.json")
    domain, scheme = data["website_domain"], data["link_scheme"]
    results = set()
    for case in data["parse"]:
        got = _read_link(case["link"], domain, scheme)
        if isinstance(got, str):
            assert case["result"] == got, case["id"]
        else:
            assert (case["result"], case["kind"], case["fields"]) == ("valid", got[0], _oidc_view(got)), case["id"]
        results.add(case["result"] if case["result"] != "valid" else f"valid {case['kind']}")
        trimmed = _LINK_WHITESPACE.sub("", case["link"])
        found = _link_kind(trimmed, domain, scheme)
        web = found is not None and found[0] in ("user", "community") and _ascii_lower(trimmed).startswith("https://")
        assert case["web"] == web, case["id"]
    assert results == {
        "valid user", "valid community", "valid migration", "valid oidc",
        "not_a_usir_link", "too_long", "malformed", "unsupported_version",
    }


def _oidc_view(got: tuple[str, dict[str, Any]]) -> dict[str, Any]:
    kind, fields = got
    if kind != "oidc":
        return fields
    return {k: fields[k] for k in ("state", "id_token", "error") if k in fields}


def test_links_are_written_with_the_encoding_rules() -> None:
    data = _load("links/links.json")
    domain, scheme = data["website_domain"], data["link_scheme"]
    kinds = set()
    for case in data["build"]:
        fields = case["fields"]
        kinds.add(case["kind"])
        if case["kind"] == "user":
            parts = [_quote(fields["user_id"]), fields["master_key"]]
            if "current_key" in fields:
                parts.append(fields["current_key"])
            fragment = "/".join(parts)
        elif case["kind"] == "community":
            fragment = f"{_quote(fields['server_name'])}/{_quote(fields['space_id'])}"
        else:
            packed = b"".join(
                bytes([ipaddress.ip_address(a["ip"]).version]) + ipaddress.ip_address(a["ip"]).packed
                + a["port"].to_bytes(2, "big")
                for a in fields["addresses"]
            )
            fragment = "/".join(
                [str(fields["version"]), _quote(fields["user_id"]), fields["device_id"], fields["public_key"],
                 fields["key"], _b64url(packed)]
            )
        short = {"user": "u", "community": "c", "migration": "m"}[case["kind"]]
        assert case["app_link"] == f"{scheme}://{short}#{fragment}", case["id"]
        if case["kind"] == "migration":
            assert "web_link" not in case
        else:
            assert case["web_link"] == f"https://{domain}/{short}#{fragment}", case["id"]
        for link in (case["app_link"], case.get("web_link")):
            if link:
                assert _read_link(link, domain, scheme) == (case["kind"], fields), case["id"]
    assert kinds == {"user", "community", "migration"}


def test_link_vectors_use_the_constants() -> None:
    constants = (ROOT / "contracts" / "constants.yaml").read_text(encoding="utf-8")
    data = _load("links/links.json")
    assert re.search(rf"name: website_domain\n\s+value: {re.escape(data['website_domain'])}\n", constants)
    assert re.search(rf"name: link_scheme\n\s+value: {re.escape(data['link_scheme'])}\n", constants)


# ---------------------------------------------------------------------------
# Sealed records (contracts/formats/sealed-record.md), read a second way: HKDF and
# ChaCha20-Poly1305 from `cryptography`, HChaCha20 written out here, and the checks
# in the order of the format's table.

SEALED_FIELDS = {"v", "format", "kid", "nonce", "ciphertext"}
SEALED_RESULTS = {
    "valid",
    "malformed",
    "newer_format",
    "bad_encoding",
    "other_record_key",
    "bad_tag",
    "not_canonical",
    "room_mismatch",
}


def _rotl32(value: int, shift: int) -> int:
    return ((value << shift) | (value >> (32 - shift))) & 0xFFFFFFFF


def _hchacha20(key: bytes, nonce16: bytes) -> bytes:
    """draft-irtf-cfrg-xchacha-03, section 2.2."""
    state = [0x61707865, 0x3320646E, 0x79622D32, 0x6B206574]
    state += [int.from_bytes(key[i : i + 4], "little") for i in range(0, 32, 4)]
    state += [int.from_bytes(nonce16[i : i + 4], "little") for i in range(0, 16, 4)]

    def quarter(a: int, b: int, c: int, d: int) -> None:
        state[a] = (state[a] + state[b]) & 0xFFFFFFFF
        state[d] = _rotl32(state[d] ^ state[a], 16)
        state[c] = (state[c] + state[d]) & 0xFFFFFFFF
        state[b] = _rotl32(state[b] ^ state[c], 12)
        state[a] = (state[a] + state[b]) & 0xFFFFFFFF
        state[d] = _rotl32(state[d] ^ state[a], 8)
        state[c] = (state[c] + state[d]) & 0xFFFFFFFF
        state[b] = _rotl32(state[b] ^ state[c], 7)

    for _ in range(10):
        quarter(0, 4, 8, 12)
        quarter(1, 5, 9, 13)
        quarter(2, 6, 10, 14)
        quarter(3, 7, 11, 15)
        quarter(0, 5, 10, 15)
        quarter(1, 6, 11, 12)
        quarter(2, 7, 8, 13)
        quarter(3, 4, 9, 14)
    return b"".join(word.to_bytes(4, "little") for word in state[0:4] + state[12:16])


def _xchacha(key: bytes, nonce: bytes) -> tuple[ChaCha20Poly1305, bytes]:
    assert len(key) == 32 and len(nonce) == 24
    return ChaCha20Poly1305(_hchacha20(key, nonce[:16])), bytes(4) + nonce[16:]


def test_xchacha20_poly1305_matches_the_draft() -> None:
    # draft-irtf-cfrg-xchacha-03, sections 2.2.1 and A.3.1.
    key = bytes(range(32))
    assert _hchacha20(key, bytes.fromhex("000000090000004a0000000031415927")).hex() == (
        "82413b4227b27bfed30e42508a877d73a0f9e4d58a74a853c12ec41326d3ecdc"
    )
    plaintext = (
        b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, "
        b"sunscreen would be it."
    )
    aead, nonce = _xchacha(bytes(range(0x80, 0xA0)), bytes(range(0x40, 0x58)))
    sealed = aead.encrypt(nonce, plaintext, bytes.fromhex("50515253c0c1c2c3c4c5c6c7"))
    assert sealed.hex() == (
        "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb"
        "731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b452"
        "2f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff9"
        "21f9664c97637da9768812f615c68b13b52e"
        "c0875924c1c7987947deafd8780acf49"
    )


def _sealed_derive(record_key: bytes, label: str, length: int) -> bytes:
    return HKDF(algorithm=hashes.SHA256(), length=length, salt=b"", info=label.encode("ascii")).derive(record_key)


def _sealed_aad(ctx: str, user_id: str, room_id: str) -> bytes:
    return _canonical_bytes({"ctx": ctx, "user_id": user_id, "room_id": room_id})


def _canonical_bytes(value: Any) -> bytes:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode("utf-8")


def _is_integer(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _open_sealed(record_key: bytes, ctx: str, user_id: str, room_id: str, sealed: Any) -> Any:
    """The record, or the reason code of the first check of the format's table that fails."""
    if not isinstance(sealed, dict) or not _within_limits(sealed):
        return "malformed"
    v, fmt = sealed.get("v"), sealed.get("format")
    if (_is_integer(v) and v > 1) or (
        isinstance(fmt, str) and fmt.startswith("usir-sealed-v") and fmt != "usir-sealed-v1"
    ):
        return "newer_format"
    if set(sealed) != SEALED_FIELDS or not _is_integer(v) or v != 1 or fmt != "usir-sealed-v1":
        return "malformed"
    if not all(isinstance(sealed[name], str) for name in ("kid", "nonce", "ciphertext")):
        return "malformed"
    kid = _unb64url(sealed["kid"])
    if kid is None or len(kid) != 8:
        return "bad_encoding"
    if kid != _sealed_derive(record_key, "usir-sealed-v1:kid", 8):
        return "other_record_key"
    nonce, ciphertext = _unb64url(sealed["nonce"]), _unb64url(sealed["ciphertext"])
    if nonce is None or len(nonce) != 24 or ciphertext is None or len(ciphertext) < 16:
        return "bad_encoding"
    aead, short_nonce = _xchacha(_sealed_derive(record_key, "usir-sealed-v1:key", 32), nonce)
    try:
        plaintext = aead.decrypt(short_nonce, ciphertext, _sealed_aad(ctx, user_id, room_id))
    except InvalidTag:
        return "bad_tag"
    try:
        text = plaintext.decode("utf-8")
    except UnicodeDecodeError:
        return "not_canonical"
    record = _strict_json(text)
    if record is NOT_JSON or not isinstance(record, dict) or not _within_limits(record):
        return "not_canonical"
    if _canonical_bytes(record) != plaintext:
        return "not_canonical"
    if record.get("room_id") != room_id:
        return "room_mismatch"
    return record


def _open_sealed_text(record_key: bytes, ctx: str, user_id: str, room_id: str, text: str) -> Any:
    """_open_sealed of JSON text: what the strict reader refuses is malformed."""
    sealed = _strict_json(text)
    if sealed is NOT_JSON:
        return "malformed"
    return _open_sealed(record_key, ctx, user_id, room_id, sealed)


def _sealed_keys(data: dict) -> dict[str, bytes]:
    keys = {name: _unb64url(value) for name, value in data["keys"].items()}
    assert all(key is not None and len(key) == 32 for key in keys.values())
    return keys  # type: ignore[return-value]


def test_sealed_keys_derive_with_openssl() -> None:
    data = _load("sealed/sealed.json")
    keys = _sealed_keys(data)
    assert {case["key"] for case in data["derive"]} == set(keys)
    for case in data["derive"]:
        key = keys[case["key"]]
        assert case["encryption_key"] == _b64url(_sealed_derive(key, "usir-sealed-v1:key", 32))
        assert case["kid"] == _b64url(_sealed_derive(key, "usir-sealed-v1:kid", 8))
    # Two keys, two key IDs, and neither is the record key itself.
    assert len({case["kid"] for case in data["derive"]}) == len(keys)
    assert all(case["encryption_key"] != data["keys"][case["key"]] for case in data["derive"])


def test_sealing_agrees_with_a_second_implementation() -> None:
    data = _load("sealed/sealed.json")
    keys = _sealed_keys(data)
    for case in data["seal"]:
        key, sealed = keys[case["key"]], case["sealed"]
        aad = _sealed_aad(case["ctx"], case["user_id"], case["room_id"])
        assert case["additional_data"].encode("utf-8") == aad, case["id"]
        assert case["plaintext"].encode("utf-8") == _canonical_bytes(case["record"]), case["id"]
        assert case["record"]["room_id"] == case["room_id"], case["id"]
        nonce = _unb64url(case["nonce"])
        assert nonce is not None and len(nonce) == 24, case["id"]
        aead, short_nonce = _xchacha(_sealed_derive(key, "usir-sealed-v1:key", 32), nonce)
        expected = {
            "v": 1,
            "format": "usir-sealed-v1",
            "kid": _b64url(_sealed_derive(key, "usir-sealed-v1:kid", 8)),
            "nonce": case["nonce"],
            "ciphertext": _b64url(aead.encrypt(short_nonce, case["plaintext"].encode("utf-8"), aad)),
        }
        assert sealed == expected, case["id"]
    # Every seal uses its own nonce.
    assert len({case["nonce"] for case in data["seal"]}) == len(data["seal"])


def test_opening_agrees_with_a_second_reader() -> None:
    data = _load("sealed/sealed.json")
    keys = _sealed_keys(data)
    seen = set()
    for case in data["open"]:
        assert case["result"] in SEALED_RESULTS, case["id"]
        got = _open_sealed(keys[case["key"]], case["ctx"], case["user_id"], case["room_id"], case["sealed"])
        if case["result"] == "valid":
            assert got == case["record"], case["id"]
        else:
            assert got == case["result"], case["id"]
            assert "record" not in case, case["id"]
        seen.add(case["result"])
    assert seen == SEALED_RESULTS
    # Every sealed case opens.
    valid = [case["sealed"] for case in data["open"] if case["result"] == "valid"]
    assert all(case["sealed"] in valid for case in data["seal"])


def test_envelopes_read_from_their_text_agree_with_a_second_reader() -> None:
    data = _load("sealed/sealed.json")
    keys = _sealed_keys(data)
    results = []
    for case in data["texts"]:
        got = _open_sealed_text(keys[case["key"]], case["ctx"], case["user_id"], case["room_id"], case["text"])
        if case["result"] == "valid":
            assert got == case["record"], case["id"]
        else:
            assert got == case["result"], case["id"]
            assert "record" not in case, case["id"]
        results.append(case["result"])
    # A text that parses opens like the value; every other one is malformed, but for the
    # envelope of a newer format nested exactly as deep as canonical JSON allows.
    assert "valid" in results and set(results) == {"valid", "malformed", "newer_format"}
    by_id = {case["id"]: case["result"] for case in data["texts"]}
    assert (by_id["depth-128"], by_id["depth-129"]) == ("newer_format", "malformed")
    # Read without the limits, the same texts would give other answers: a newer format
    # (never rewritten) for v beyond the range, a duplicate v or a lone surrogate in format.
    lax = {case["id"]: json.loads(case["text"]) for case in data["texts"] if case["id"] != "not-json"}
    assert lax["v-huge-integer"]["v"] > 1 and lax["duplicate-v"]["v"] == 2
    assert lax["lone-surrogate"]["format"].startswith("usir-sealed-v")


# The envelope schema cannot see unused bits in the last character of the ciphertext.
SEALED_SCHEMA_BLIND = {"ciphertext-trailing-bits"}


def test_the_envelope_schema_agrees_with_the_shape_checks() -> None:
    validator = _schema_validator("formats/sealed-record.schema.json")
    for case in _load("sealed/sealed.json")["open"]:
        if case["result"] in ("valid", "bad_tag", "not_canonical", "room_mismatch"):
            assert validator.is_valid(case["sealed"]), case["id"]
        elif case["result"] in ("malformed", "newer_format", "bad_encoding"):
            assert validator.is_valid(case["sealed"]) == (case["id"] in SEALED_SCHEMA_BLIND), case["id"]


def test_the_sealed_examples_are_the_first_vector() -> None:
    """The examples of sealed-record.schema.json and org.usir.dm.peer are the vector dm-peer-confirmed."""
    data = _load("sealed/sealed.json")
    case = next(c for c in data["seal"] if c["id"] == "dm-peer-confirmed")
    contracts = ROOT / "contracts"
    envelope = json.loads((contracts / "formats/sealed-record.schema.json").read_text(encoding="utf-8"))
    peer = json.loads((contracts / "events/dm/org.usir.dm.peer.schema.json").read_text(encoding="utf-8"))
    assert envelope["examples"] == [case["sealed"]]
    assert peer["examples"][0] == case["sealed"]
    assert peer["x-usir"]["plaintext_examples"][0] == case["record"]
    assert peer["x-usir"]["sealed_ctx"] == case["ctx"]


# ---------------------------------------------------------------------------
# The record key with its master key ("记录密钥" in contracts/formats/sealed-record.md),
# read a second way: the shape of both texts from regular expressions.

_RECORD_KEY_TEXT = re.compile(r"[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]")
_MASTER_KEY_TEXT = re.compile(r"[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]")


def _record_and_master_key(fields: dict) -> dict[str, str] | None:
    """Both keys as a case has them, or None when one is not written as it has to be."""
    record_key, master_key = fields["record_key"], fields["master_key"]
    if not _RECORD_KEY_TEXT.fullmatch(record_key) or not _MASTER_KEY_TEXT.fullmatch(master_key):
        return None
    return {
        "record_key_hex": base64.urlsafe_b64decode(record_key + "=").hex(),
        "master_key_hex": base64.b64decode(master_key + "=").hex(),
    }


def _read_record_key_secret(text: str) -> dict[str, str] | str:
    """The keys, or the reason code of the first check of the format's table that fails."""
    secret = _strict_json(text)
    if not isinstance(secret, dict) or not _within_limits(secret):
        return "malformed"
    version = secret.get("v")
    if _is_integer(version) and version > 1:
        return "unsupported_version"
    texts = [secret.get("record_key"), secret.get("master_key")]
    if len(secret) != 3 or not _is_integer(version) or version != 1 or not all(isinstance(t, str) for t in texts):
        return "malformed"
    return _record_and_master_key(secret) or "bad_encoding"


def _keys_in(case: dict) -> dict[str, str]:
    return {name: value for name, value in case.items() if name.endswith("_hex")}


def test_record_key_secrets_agree_with_a_second_reader() -> None:
    results = set()
    for case in _load("sealed/record-key.json")["secrets"]:
        got = _read_record_key_secret(case["text"])
        if isinstance(got, str):
            assert (got, _keys_in(case)) == (case["result"], {}), case["id"]
        else:
            assert (case["result"], _keys_in(case)) == ("valid", got), case["id"]
        results.add(case["result"])
    assert results == {"valid", "malformed", "unsupported_version", "bad_encoding"}


def test_record_key_messages_agree_with_a_second_reader() -> None:
    results = set()
    for case in _load("sealed/record-key.json")["messages"]:
        content = case["content"]
        texts = [content.get("record_key"), content.get("master_key")] if isinstance(content, dict) else [None]
        got = None
        if all(isinstance(t, str) for t in texts) and content.get("v") is not True and content.get("v") == 1:
            got = _record_and_master_key(content)
        assert (case["result"], _keys_in(case)) == ("ignored" if got is None else "valid", got or {}), case["id"]
        results.add(case["result"])
        # What the device remembers of recovery keys reads for itself.
        has_more = got is not None and "storage_keys" in content
        assert case.get("remembered") == (_read_storage_keys(content["storage_keys"]) if has_more else None), case["id"]
        results.add(case.get("remembered", {}).get("result"))
    assert results == {"valid", "ignored", "malformed", "unsupported_version", None}


def test_record_keys_are_written_canonically() -> None:
    cases = _load("sealed/record-key.json")["write"]
    for case in cases:
        assert _record_and_master_key(case["message"]) == _keys_in(case), case["id"]
        assert case["message"]["v"] == 1 and len(case["message"]) == 3, case["id"]
        assert case["secret"].encode("utf-8") == _canonical_bytes(case["message"]), case["id"]
    assert len(cases) == 2


def test_the_record_key_schemas_agree_with_the_readers() -> None:
    data = _load("sealed/record-key.json")
    secret = _schema_validator("formats/record-key-secret.schema.json")
    for case in data["secrets"]:
        value = _strict_json(case["text"])
        if value is not NOT_JSON:
            assert secret.is_valid(value) == (case["result"] == "valid"), case["id"]
    message = _schema_validator("events/identity/org.usir.device.record_key.schema.json")
    for case in data["messages"]:
        # The schemas of events let later versions through; this reader ignores them.
        expected = case["result"] == "valid" or case["id"] == "version-2"
        # A reader takes the record key from more than what a device writes.
        expected = expected and case.get("remembered", {"result": "valid"})["result"] == "valid"
        assert message.is_valid(case["content"]) == expected, case["id"]
    first = data["write"][0]
    assert _load_schema("formats/record-key-secret.schema.json")["examples"] == [json.loads(first["secret"])]
    [remembers] = [case["content"] for case in data["messages"] if case["id"] == "with-what-is-remembered"]
    examples = _load_schema("events/identity/org.usir.device.record_key.schema.json")["examples"]
    assert examples == [first["message"], remembers]


# ---------------------------------------------------------------------------
# Backup files (contracts/formats/backup.md), read a second way. A result is the reason
# code, or what the reader got.

BACKUP_MARK = b"usir-backup-v"
BACKUP_SPACE = re.compile("^[\t-\r \x85\xa0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+|"
                          "[\t-\r \x85\xa0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+$")
BACKUP_SECRETS = {
    "m.cross_signing.master",
    "m.cross_signing.self_signing",
    "m.cross_signing.user_signing",
    "m.megolm_backup.v1",
    "org.usir.record_key",
}
# A hundred million days after 1970: ECMAScript and Dart have no later date.
LAST_DATE = 100_000_000 * 24 * 60 * 60 * 1000
ACCOUNT = re.compile(r"@(?:u[a-z2-7]{16}|k[a-z2-7]{32}):(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?")


def _bytes_of(pieces: list[dict], base: bytes = b"") -> bytes:
    out = io.BytesIO()
    for piece in pieces:
        match piece:
            case {"text": text}:
                out.write(text.encode("utf-8"))
            case {"base": [start, end]}:
                out.write(base[start:end])
            case {"hex": digits}:
                out.write(bytes.fromhex(digits) * piece.get("times", 1))
            case _:
                raise AssertionError(piece)
    return out.getvalue()


def _backup_password(text: str) -> bytes:
    return BACKUP_SPACE.sub("", unicodedata.normalize("NFKC", text)).encode("utf-8")


def _backup_keys(password: str, start: bytes) -> tuple[bytes, bytes, bytes]:
    """Argon2id's output, the key of the body and the check value, for the first 39 bytes."""
    memory, passes, salt = int.from_bytes(start[15:19], "big"), int.from_bytes(start[19:23], "big"), start[23:39]
    stretched = Argon2id(salt=salt, length=32, iterations=passes, lanes=1, memory_cost=memory).derive(_backup_password(password))
    body, check = (
        HKDF(algorithm=hashes.SHA256(), length=32, salt=b"", info=info).derive(stretched)
        for info in (b"usir-backup-v1:body", b"usir-backup-v1:check" + start)
    )
    return stretched, body, check


def _open_backup(password: str, data: bytes) -> bytes | str:
    if data[:13] != BACKUP_MARK:
        return "not_a_backup"
    if data[13:15] != b"1\n":
        return "newer_format"
    if len(data) < 71:
        return "damaged"
    memory, passes = int.from_bytes(data[15:19], "big"), int.from_bytes(data[19:23], "big")
    if not 19456 <= memory <= 524288 or passes < 2 or memory * passes > 2097152:
        return "bad_params"
    _, key, check = _backup_keys(password, data[:39])
    if check != data[39:71]:
        return "wrong_password"
    opened, stream, number = [], io.BytesIO(data[71:]), 0
    while True:
        chunk = stream.read(65552)
        more = stream.read(1)
        stream.seek(-len(more), io.SEEK_CUR)
        if len(chunk) <= 16:
            return "damaged"
        nonce = number.to_bytes(11, "big") + (b"\0" if more else b"\1")
        try:
            opened.append(ChaCha20Poly1305(key).decrypt(nonce, chunk, None))
        except InvalidTag:
            return "damaged"
        if not more:
            return b"".join(opened)
        number += 1


def _name_ok(name: bytes) -> bool:
    parts = name.split(b"/")
    allowed = b"abcdefghijklmnopqrstuvwxyz0123456789._-"
    return len(name) <= 100 and all(part and part[0] in allowed[:36] and all(c in allowed for c in part) for part in parts)


def _untar(data: bytes) -> list[tuple[str, bytes]] | str:
    """By the table of the header in backup.md, field by field."""
    items = []
    while data[:512] != bytes(512):
        header, rest = data[:512], data[512:]
        if len(header) < 512 or not re.fullmatch(rb"[0-7]{11}\0", header[124:136]):
            return "malformed"
        name, size = header[:100].split(b"\0")[0], int(header[124:135], 8)
        fields = {
            0: name,
            100: b"0000600\0",
            108: b"0000000\0",
            116: b"0000000\0",
            124: header[124:136],
            136: b"00000000000\0",
            148: f"{sum(header) - sum(header[148:156]) + 8 * 32:06o}\0 ".encode(),
            156: b"0",
            257: b"ustar\x0000",
        }
        covered = set()
        for offset, value in fields.items():
            if header[offset : offset + len(value)] != value:
                return "malformed"
            covered.update(range(offset, offset + len(value)))
        if any(header[i] for i in range(512) if i not in covered) or not _name_ok(name):
            return "malformed"
        padded = (size + 511) // 512 * 512
        if len(rest) < padded or any(rest[size:padded]):
            return "malformed"
        items.append((name.decode("ascii"), rest[:size]))
        data = rest[padded:]
    return items if data == bytes(1024) else "malformed"


def _backup_object(content: bytes) -> dict | None:
    try:
        value = _strict_json(content.decode("utf-8"))
    except UnicodeDecodeError:
        return None
    return value if isinstance(value, dict) and _within_limits(value) else None


def _ordinary_object(text: bytes) -> dict | None:
    try:
        value = json.loads(text.decode("utf-8"), parse_constant=_refuse)
    except (ValueError, RecursionError):
        return None
    return value if isinstance(value, dict) and _depth(value) < 128 else None


def _backup_lines(content: bytes) -> list[dict | None]:
    return [_ordinary_object(line.removesuffix(b"\n")) for line in io.BytesIO(content)]


def _backup_identity(item: dict | None, user_id: str) -> str:
    seed = _unb64url(item.get("seed")) if item else None
    if item is None or seed is None or len(seed) != 16 or not isinstance(item.get("chain"), list):
        return "malformed"
    current = _public_key(_hkdf(seed, "usir:identity:v1"))
    root_id = user_id[2:].split(":")[0]
    if not item["chain"]:
        return "valid" if root_id == _key_id(current) else "root_key_mismatch"
    if _KEY_USER.fullmatch(user_id) is None:
        return _check_chain_shape(item["chain"]) or "root_key_mismatch"
    keys = _check_own_chain(item["chain"], user_id, _b64url(current))
    return keys if isinstance(keys, str) else "valid"


def _backup_files(files: list[tuple[bytes, list[bytes]]]) -> tuple[list[dict], list[str], int]:
    """From the descriptions with their pieces: the whole files, the roles of a later version,
    and how many could not be read."""
    whole, later, lost = [], set(), 0
    for description, content in files:
        said = _ordinary_object(description) or {}
        role, size = said.get("role"), said.get("size")
        if isinstance(role, str) and role not in ("picture", "document", "voice", "small"):
            later.add(role)
            continue
        texts = {name: said.get(name) for name in ("conversation", "message", "event_id", "role", "unproven")}
        may_be_missing = {"event_id", "unproven"}
        if {name for name, text in texts.items() if not isinstance(text, str)} - may_be_missing:
            lost += 1
            continue
        if not all(isinstance(texts[name], str | None) for name in may_be_missing):
            lost += 1
            continue
        if type(size) is not int or not 0 <= size < 1 << 53:
            lost += 1
            continue
        if texts["unproven"] not in (None, "doubt"):
            texts["unproven"] = "old_backup"
        needed = (size + (1 << 20) - 1) >> 20
        in_place = [len(piece) == min(1 << 20, size - (at << 20)) for at, piece in enumerate(content[:needed])]
        if len(in_place) == needed and all(in_place):
            whole.append(texts | {"size": size, "sha256": hashlib.sha256(b"".join(content[:needed])).hexdigest()})
            lost += len(content) > needed
        else:
            lost += 1
    return whole, sorted(later), lost


def _read_backup_items(items: list[tuple[str, bytes]]) -> dict | str:
    stages = ["manifest.json", "identity.json", "secrets.json", "room-keys", "archive", "attachments"]
    got: dict[str, Any] = {"identity": None, "secrets": [], "room_keys": 0, "archive": {}}
    unknown: dict[str, list[str]] = {"items": [], "secrets": [], "archive": []}
    lost = {"room_keys": 0, "archive": 0}
    seen: list[str] = []
    talk = None
    files: list[tuple[bytes, list[bytes]]] = []
    # The names that may come next among the files.
    next_names = {"attachments/000000001.json"}
    if not items or items[0][0] != "manifest.json":
        return "malformed"
    for name, content in items:
        file = re.fullmatch(r"attachments/([0-9]{9})(\.json|/[0-9]{6})", name)
        if file:
            stage = "attachments"
        else:
            stage = re.sub(r"/[0-9]{6}\.jsonl$", "", name) if name.startswith(("room-keys/", "archive/")) else name
            if stage not in stages[:5] or (stage == name) != name.endswith(".json"):
                unknown["items"].append(name)
                continue
        earlier = seen.count(stage)
        if any(stages.index(other) > stages.index(stage) for other in seen):
            return "malformed"
        if file:
            if name not in next_names:
                return "malformed"
            piece = 0 if file[2] == ".json" else int(file[2][1:])
            next_names = {f"attachments/{file[1]}/{piece + 1:06}", f"attachments/{int(file[1]) + 1:09}.json"}
        elif name != (stage if stage == name else f"{stage}/{earlier + 1:06}.jsonl") or (stage == name and earlier):
            return "malformed"
        if len(content) > 8 * 1024 * 1024:
            return "malformed"
        seen.append(stage)
        if stage == "manifest.json":
            manifest = _backup_object(content)
            version = manifest.get("v") if manifest else None
            if type(version) is int and version > 1:
                return "unsupported_version"
            if manifest is None or type(version) is not int or version != 1 or not _is_ts(manifest.get("created_ts")):
                return "malformed"
            if manifest["created_ts"] > LAST_DATE:
                return "malformed"
            if not isinstance(manifest.get("user_id"), str) or not ACCOUNT.fullmatch(manifest["user_id"]):
                return "malformed"
            got |= {"user_id": manifest["user_id"], "created_ts": manifest["created_ts"]}
        elif stage == "identity.json":
            got["identity"] = _backup_identity(_backup_object(content), got["user_id"])
        elif stage == "secrets.json":
            item = _backup_object(content) or {}
            secrets = item.get("secrets")
            typed = isinstance(secrets, dict) and all(isinstance(value, str) for value in secrets.values())
            backup_version = item.get("key_backup_version", "?")
            if typed and isinstance(backup_version, str) and backup_version != "":
                got["secrets"] = sorted(BACKUP_SECRETS.intersection(secrets))
                unknown["secrets"] = sorted(set(secrets) - BACKUP_SECRETS)
            else:
                got["secrets"] = None
        elif stage == "room-keys":
            lines = _backup_lines(content)
            lost["room_keys"] += lines.count(None)
            got["room_keys"] += len(lines) - lines.count(None)
        elif file:
            if file[2] == ".json":
                files.append((content, []))
            else:
                files[-1][1].append(content)
        else:
            for line in _backup_lines(content):
                kind, value = next(iter(line.items())) if line is not None and len(line) == 1 else ("", None)
                if kind not in ("", "setting", "record", "conversation", "unread", "message"):
                    unknown["archive"] = sorted({*unknown["archive"], kind})
                    continue
                usable = isinstance(value, dict)
                if usable and kind == "conversation":
                    usable = isinstance(value.get("id"), str)
                    talk = value["id"] if usable else talk
                elif usable and kind in ("unread", "message"):
                    usable = talk is not None and value.get("conversation") == talk
                if usable:
                    got["archive"][kind] = got["archive"].get(kind, 0) + 1
                else:
                    lost["archive"] += 1
    regular_without_identity = got["user_id"].startswith("@u") and got["identity"] is None
    if "secrets.json" in seen and got["identity"] != "valid" and not regular_without_identity:
        got["secrets"], unknown["secrets"] = None, []
    whole, roles, lost_files = _backup_files(files)
    return {**got, "files": whole, "unknown": {**unknown, "files": roles}, "unreadable": {**lost, "files": lost_files}}


def _expected_outcome(case: dict) -> dict | str:
    if case["result"] != "valid":
        return case["result"]
    fields = ("user_id", "created_ts", "identity", "secrets", "room_keys", "archive", "files", "unknown", "unreadable")
    return {name: case[name] for name in fields}


def test_backup_passwords_normalize_and_derive_with_openssl() -> None:
    data = _load("backup/password.json")
    for case in data["normalize"]:
        got = _backup_password(case["password"])
        assert (got.hex(), got.decode("utf-8")) == (case["utf8_hex"], case["normalized"]), case["id"]
        assert case["chars"] == len(case["normalized"]), case["id"]
        kinds = {unicodedata.category(character) for character in case["normalized"]}
        simple = kinds <= {"Nd", "Nl", "No"} or len(set(case["normalized"])) < 3
        as_new = "too_short" if case["chars"] < 12 else "too_simple" if simple else "fine"
        assert case["for_export"] == as_new, case["id"]
    for case in data["derive"]:
        start = b"usir-backup-v1\n" + case["m_kib"].to_bytes(4, "big") + case["t"].to_bytes(4, "big")
        start += bytes.fromhex(case["salt_hex"])
        assert start.hex() == case["header_start_hex"] and len(start) == 39, case["id"]
        keys = [key.hex() for key in _backup_keys(case["password"], start)]
        assert keys == [case["argon2id_hex"], case["body_key_hex"], case["check_hex"]], case["id"]
    # What an export uses is among them.
    assert any((case["m_kib"], case["t"]) == (131072, 3) for case in data["derive"])


def test_argon2id_gives_the_answer_of_the_reference_implementation() -> None:
    # phc-winner-argon2, src/test.c: v=19, t=2, m=16, p=1.
    derived = Argon2id(salt=b"somesalt", length=32, iterations=2, lanes=1, memory_cost=65536).derive(b"password")
    assert derived.hex() == "09316115d5cf24ed5a15a31a3ba326e5cf32edc24702987c02b6566f61913cf7"


def test_the_tar_files_of_backups_agree_with_a_second_reader_and_tarfile() -> None:
    data = _load("backup/tar.json")
    for case in data["write"]:
        tar = _bytes_of(case["tar"])
        items = [(item["name"], _bytes_of(item["content"])) for item in case["items"]]
        assert (len(tar), hashlib.sha256(tar).hexdigest()) == (case["size"], case["sha256"]), case["id"]
        assert _untar(tar) == items, case["id"]
        with tarfile.open(fileobj=io.BytesIO(tar), mode="r:") as archive:
            members = archive.getmembers()
            assert all(member.isreg() and member.mode == 0o600 and member.mtime == 0 for member in members), case["id"]
            contents = [archive.extractfile(member) for member in members]
            assert [(m.name, c.read() if c else b"") for m, c in zip(members, contents)] == items, case["id"]
    for case in data["refuse"]:
        assert _untar(_bytes_of(case["tar"])) == case["error"], case["id"]


def test_the_items_of_backups_agree_with_a_second_reader() -> None:
    for case in _load("backup/body.json")["cases"]:
        items = [(item["name"], _bytes_of(item["content"])) for item in case["items"]]
        assert _read_backup_items(items) == _expected_outcome(case), case["id"]


def test_the_record_key_in_the_backups_belongs_to_their_master_key() -> None:
    master_keys, belongs_to = set(), set()
    for case in _load("backup/body.json")["cases"]:
        for item in case["items"]:
            content = _backup_object(_bytes_of(item["content"])) if item["name"] == "secrets.json" else None
            secrets = content.get("secrets") if content else None
            if not isinstance(secrets, dict):
                continue
            if isinstance(secrets.get("m.cross_signing.master"), str):
                private = base64.b64decode(secrets["m.cross_signing.master"] + "=")
                master_keys.add(_public_key(private).hex())
            if isinstance(secrets.get("org.usir.record_key"), str):
                keys = _read_record_key_secret(secrets["org.usir.record_key"])
                assert isinstance(keys, dict), case["id"]
                belongs_to.add(keys["master_key_hex"])
    assert len(master_keys) == 1 and belongs_to == master_keys


def test_backup_files_agree_with_a_second_implementation() -> None:
    data = _load("backup/file.json")
    files = {}
    for case in data["seal"]:
        body = _bytes_of(case["body"])
        start = b"usir-backup-v1\n" + case["m_kib"].to_bytes(4, "big") + case["t"].to_bytes(4, "big")
        start += bytes.fromhex(case["salt_hex"])
        _, key, check = _backup_keys(case["password"], start)
        chunks = []
        for number, at in enumerate(range(0, len(body), 65536)):
            last = at + 65536 >= len(body)
            chunks.append(ChaCha20Poly1305(key).encrypt(number.to_bytes(11, "big") + bytes([last]), body[at : at + 65536], None))
        file = files[case["id"]] = start + check + b"".join(chunks)
        assert (len(body), len(file)) == (case["body_size"], case["file_size"]), case["id"]
        assert file[:71].hex() == case["header_hex"], case["id"]
        assert [chunk[-16:].hex() for chunk in chunks] == case["tags_hex"], case["id"]
        assert hashlib.sha256(file).hexdigest() == case["file_sha256"], case["id"]
        assert _open_backup(case["password"], file) == body, case["id"]
    # Every file has its own salt.
    assert len({case["salt_hex"] for case in data["seal"]}) == len(files)
    for case in data["open"]:
        assert _open_backup(case["password"], _bytes_of(case["file"], files[case["base"]])) == case["error"], case["id"]
    for case in data["samples"]:
        body = _open_backup(case["password"], base64.b64decode(case["file_base64"], validate=True))
        assert isinstance(body, bytes) and hashlib.sha256(body).hexdigest() == case["body_sha256"], case["id"]
        items = _untar(body)
        assert isinstance(items, list), case["id"]
        assert _read_backup_items(items) == _expected_outcome(case), case["id"]


# ---------------------------------------------------------------------------
# Two phones face to face (wp4-migration.md)


def _check_hello(case: dict, public_key: bytes) -> str:
    said = _strict_json(case["text"])
    if not isinstance(said, dict) or not _within_limits(said):
        return "malformed"
    if said.get("ctx") != "usir:migration:v1":
        return "wrong_ctx"
    if type(said.get("v")) is int and said["v"] > 1:
        return "unsupported_version"
    of_device = case["device"] is not None
    kinds = {"ctx": str, "v": int, "role": str, "user_id": str, "handshake": str, "sig": type(said.get("sig"))}
    if of_device:
        kinds["device_id"] = str
    if of_device and said.get("role") == "old":
        kinds["commit"] = str
    if said.keys() != kinds.keys() or any(type(said[name]) is not kind for name, kind in kinds.items()):
        return "malformed"
    binary = {name: _unb64url(said[name]) for name in ("handshake", "commit") if name in said}
    if said["v"] != 1 or said["role"] not in {"old", "new"} or any(len(b or b"") != 32 for b in binary.values()):
        return "malformed"
    device = case["device"] or {}
    for reason, is_right in {
        "wrong_role": said["role"] == case["role"],
        "wrong_account": said["user_id"] == case["user_id"],
        "wrong_handshake": said["handshake"] == case["handshake"],
        "wrong_device": said.get("device_id") == device.get("is", said.get("device_id"))
        and (said.get("device_id") != device.get("is_not") or not of_device),
        "bad_sig_encoding": _sig_encoded(said["sig"]),
        "bad_signature": _sig_encoded(said["sig"]) and _signature_ok(said, public_key),
    }.items():
        if not is_right:
            return reason
    return "valid"


def test_hellos_agree_with_a_second_reader() -> None:
    data = _load("migration/hello.json")
    keys = {key["id"]: key for key in data["keys"]}
    for key in keys.values():
        private_key = _key(key["seed"])
        assert private_key is not None and _key(key["public_key"]) == _public_key(private_key), key["id"]
    results = set()
    for case in data["read"]:
        public_key = _key(case["public_key"])
        assert public_key is not None
        result = _check_hello(case, public_key)
        assert result == case["result"], case["id"]
        results.add(result)
        assert case.get("commit") == (json.loads(case["text"]).get("commit") if result == "valid" else None), case["id"]
    assert results == {
        "valid",
        "malformed",
        "wrong_ctx",
        "unsupported_version",
        "wrong_role",
        "wrong_account",
        "wrong_handshake",
        "wrong_device",
        "bad_sig_encoding",
        "bad_signature",
    }
    # What a phone says is canonical JSON of just these fields, signed.
    for case in data["made"]:
        said = _strict_json(case["text"])
        fields = {name: case[name] for name in ("role", "user_id", "handshake", "device_id", "commit") if name in case}
        assert said == {"ctx": "usir:migration:v1", "v": 1, **fields, "sig": said["sig"]}, case["id"]
        assert case["text"] == json.dumps(said, separators=(",", ":"), sort_keys=True), case["id"]
        private_key = _key(keys[case["key"]]["seed"])
        assert private_key is not None
        signature = Ed25519PrivateKey.from_private_bytes(private_key).sign(_signed_bytes(said))
        assert said["sig"] == _b64url(signature), case["id"]
    assert {(case["role"], "device_id" in case) for case in data["made"]} == {
        (role, of_device) for role in ("old", "new") for of_device in (True, False)
    }


def test_digits_agree_with_a_second_count() -> None:
    data = _load("migration/digits.json")
    hello = {case["id"]: case for case in _load("migration/hello.json")["made"]}["regular-old"]
    assert data["cases"][0]["commit"] == hello["commit"]
    assert data["cases"][0]["handshake"] == hello["handshake"]
    for case in data["cases"]:
        handshake, old, new = (_unb64url(case[name]) for name in ("handshake", "old", "new"))
        assert handshake and old and new and {len(handshake), len(old), len(new)} == {32}
        bound = hashlib.sha256(b"".join([b"usir:migration-commit:v1", handshake, old]))
        assert case["commit"] == _b64url(bound.digest()), case["id"]
        hashed = hashlib.sha256(b"".join([b"usir:migration-digits:v1", handshake, old, new])).hexdigest()
        assert case["digits"] == str(int(hashed[:16], 16) % 10**6).rjust(6, "0"), case["id"]
    assert any(case["digits"].startswith("0") for case in data["cases"])
    for case in data["typed"]:
        narrow = case["text"].translate({0xFF10 + digit: str(digit) for digit in range(10)})
        digits = re.sub("[^0-9]", "", narrow)
        assert case["digits"] == (digits if len(digits) == 6 else None), case["id"]


# The frames by their first byte: the name, and what the content has to be.
_FRAME_OBJECTS = {
    4: ("start", ["about_bytes"], []),
    6: ("end", ["left_out", "skipped"], []),
    8: ("done", ["conversations", "files", "left_out", "messages", "room_keys", "unsent"], ["needs_update"]),
}


def _read_frame(sent: bytes) -> dict | None:
    kind, content = sent[:1], sent[1:]
    match kind:
        case b"\x01" if len(content) <= 4096:
            try:
                return {"type": "hello", "text": content.decode()}
            except UnicodeDecodeError:
                return None
        case b"\x02" if len(content) == 32:
            return {"type": "nonce", "bytes": content}
        case b"\x03" if not content:
            return {"type": "ready"}
        case b"\x05" if content:
            return {"type": "data", "bytes": content}
        case b"\x07" if len(content) == 8:
            return {"type": "taken", "bytes_taken": struct.unpack(">Q", content)[0]}
        case b"\x09" if not content:
            return {"type": "alive"}
        case b"\x0a" if len(content) <= 64 and content.isascii():
            known = content in (b"cancelled", b"not_own", b"wrong_digits")
            return {"type": "stop", "reason": content.decode() if known else "failed"}
        case b"\x0b" if content and not len(content) & 15:
            return {"type": "have", "bytes": content}
        case b"\x04" | b"\x06" | b"\x08" if len(content) <= 4096:
            name, counts, flags = _FRAME_OBJECTS[kind[0]]
            try:
                fields = _strict_json(content.decode())
            except UnicodeDecodeError:
                return None
            if not isinstance(fields, dict) or not _within_limits(fields):
                return None
            is_count = {name: type(fields.get(name)) is int and fields[name] >= 0 for name in counts}
            if not all(is_count.values()) or any(type(fields.get(name)) is not bool for name in flags):
                return None
            return {"type": name, **{name: fields[name] for name in counts + flags}}
    return None


def _written_frame(frame: dict) -> dict:
    return {**frame, "bytes": _bytes_of(frame["bytes"])} if "bytes" in frame else frame


def test_frames_agree_with_a_second_reader() -> None:
    data = _load("migration/frames.json")
    names = set()
    for case in data["frames"]:
        sent, frame = _bytes_of(case["sent"]), _written_frame(case["frame"])
        assert _read_frame(sent) == frame, case["id"]
        assert len(sent) <= 65_519
        names.add(frame["type"])
        if sent[0] in _FRAME_OBJECTS:
            fields = {name: value for name, value in frame.items() if name != "type"}
            assert sent[1:].decode() == json.dumps(fields, separators=(",", ":"), sort_keys=True), case["id"]
    assert len(names) == 11
    assert max(len(_bytes_of(case["sent"])) for case in data["frames"]) == 65_519
    for case in data["read"]:
        assert _read_frame(_bytes_of(case["sent"])) == _written_frame(case["frame"]), case["id"]
    for case in data["refused"]:
        assert _read_frame(_bytes_of(case["sent"])) is None, case["id"]


def test_the_names_of_files_agree_with_a_second_count() -> None:
    names = {}
    for case in _load("migration/files.json")["cases"]:
        message = case["event_id"] if case["kind"] == "channel" and case["event_id"] else case["message"]
        fields = [case["conversation"], message, case["role"] == "small", case["unproven"]]
        texts = [json.dumps(field, ensure_ascii=False) for field in fields]
        text = '{{"conversation":{},"message":{},"small":{},"unproven":{}}}'.format(*texts)
        assert case["name"] == hashlib.sha256(text.encode()).hexdigest()[:32], case["id"]
        names[case["id"]] = case["name"]
    # One name for what a message has only one of, on both phones, and else a name of its own.
    assert names["direct"] == names["direct-voice"] == names["direct-document"] == names["direct-with-event"]
    assert names["channel"] == names["channel-other-id"]
    assert len(set(names.values())) == len(names) - 4
