# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of contracts/formats/identity.md (WP4).

Seeds and mnemonics, key derivation, identity declarations, key rotation
statements and the rotation chain, and key-login signatures. Like usir_ref.py
it exists only to generate and check contracts/testvectors/identity/; the
product code (core/usir-security in Rust, the server modules in Python)
implements the format on its own and is tested against the vectors.

Signatures and canonical JSON come from usir_ref.py (contracts/formats/signing.md).
"""

from __future__ import annotations

import base64
import hashlib
import re
import hmac
import pathlib
import unicodedata
from typing import Any

import nacl.exceptions
import nacl.signing
import usir_ref as ref

ROOT = pathlib.Path(__file__).resolve().parents[3]

# ---------------------------------------------------------------------------
# Seeds and mnemonics

SEED_BYTES = 16
MNEMONIC_WORDS = 12

WORDLISTS = {
    "english": "contracts/formats/bip39/english.txt",
    "chinese_simplified": "contracts/formats/bip39/chinese_simplified.txt",
}
WORDLIST_SHA256 = {
    "english": "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda",
    "chinese_simplified": "5c5942792bd8340cb8b27cd592f1015edf56a8c5b26276ee18a482428e7c5726",
}

# Unicode White_Space (PropList.txt). Python's str.split() uses a different set.
WHITE_SPACE = frozenset(
    chr(c)
    for c in [*range(0x09, 0x0E), 0x20, 0x85, 0xA0, 0x1680, *range(0x2000, 0x200B), 0x2028, 0x2029, 0x202F, 0x205F, 0x3000]
)
# Words are also separated by the zero width space.
SEPARATORS = WHITE_SPACE | {"\u200b"}
# Invisible format characters that pasted text may carry; dropped before reading.
INVISIBLE = frozenset(
    chr(c) for c in [0xAD, *range(0x200C, 0x2010), *range(0x202A, 0x202F), *range(0x2060, 0x2065), *range(0x2066, 0x206A), 0xFEFF]
)

_wordlists: dict[str, list[str]] = {}


class MnemonicError(ValueError):
    """Raised with a reason code: wrong_word_count, unknown_word or bad_checksum."""


def wordlist(language: str) -> list[str]:
    if language not in _wordlists:
        data = (ROOT / WORDLISTS[language]).read_bytes()
        if hashlib.sha256(data).hexdigest() != WORDLIST_SHA256[language]:
            raise ValueError(f"{WORDLISTS[language]} is not the BIP-39 word list")
        words = data.decode("utf-8").split("\n")
        if words[-1] != "" or len(words) != 2049 or len(set(words[:-1])) != 2048:
            raise ValueError(f"{WORDLISTS[language]}: expected 2048 distinct lines")
        _wordlists[language] = words[:-1]
    return _wordlists[language]


def _checksum(seed: bytes) -> int:
    """The first 4 bits of SHA-256(seed)."""
    return hashlib.sha256(seed).digest()[0] >> 4


def seed_to_mnemonic(seed: bytes, language: str) -> list[str]:
    """BIP-39: the 128 bits of the seed, then 4 checksum bits, as 12 indices of 11 bits."""
    if len(seed) != SEED_BYTES:
        raise ValueError("a seed has 16 bytes")
    bits = (int.from_bytes(seed, "big") << 4) | _checksum(seed)
    words = wordlist(language)
    return [words[(bits >> (11 * (MNEMONIC_WORDS - 1 - i))) & 0x7FF] for i in range(MNEMONIC_WORDS)]


def mnemonic_text(seed: bytes, language: str) -> str:
    """How the app shows a mnemonic: the words separated by one space."""
    return " ".join(seed_to_mnemonic(seed, language))


def _words_of(text: str) -> list[str]:
    text = "".join(ch for ch in text if ch not in INVISIBLE)
    text = unicodedata.normalize("NFKC", text)
    tokens: list[str] = []
    current = ""
    for ch in text:
        if ch in SEPARATORS:
            if current:
                tokens.append(current)
            current = ""
        else:
            current += ch
    if current:
        tokens.append(current)
    words: list[str] = []
    for token in tokens:
        if token.isascii():
            words.append(token.lower())
        else:
            words.extend(token)
    return words


def parse_mnemonic(text: str) -> tuple[str, bytes]:
    """The language and the seed of a mnemonic the user typed. Raises MnemonicError."""
    words = _words_of(text)
    if len(words) != MNEMONIC_WORDS:
        raise MnemonicError("wrong_word_count")
    language = "english" if words[0].isascii() else "chinese_simplified"
    table = {word: i for i, word in enumerate(wordlist(language))}
    bits = 0
    for word in words:
        if word not in table:
            raise MnemonicError("unknown_word")
        bits = (bits << 11) | table[word]
    seed = (bits >> 4).to_bytes(SEED_BYTES, "big")
    if bits & 0xF != _checksum(seed):
        raise MnemonicError("bad_checksum")
    return language, seed


# ---------------------------------------------------------------------------
# Key derivation

IDENTITY_LABEL = b"usir:identity:v1"
RECOVERY_LABEL = b"usir:recovery:v1"
DERIVED_BYTES = 32


def hkdf_sha256_extract(ikm: bytes) -> bytes:
    """RFC 5869 extract with an empty salt, which HMAC treats as HashLen zero bytes."""
    return hmac.new(b"", ikm, hashlib.sha256).digest()


def hkdf_sha256(ikm: bytes, info: bytes, length: int = DERIVED_BYTES) -> bytes:
    """RFC 5869 extract and expand."""
    prk = hkdf_sha256_extract(ikm)
    okm, block, counter = b"", b"", 1
    while len(okm) < length:
        block = hmac.new(prk, block + info + bytes([counter]), hashlib.sha256).digest()
        okm += block
        counter += 1
    return okm[:length]


def identity_signing_seed(seed: bytes) -> bytes:
    """The 32-byte Ed25519 private key (RFC 8032) of the identity key."""
    if len(seed) != SEED_BYTES:
        raise ValueError("a seed has 16 bytes")
    return hkdf_sha256(seed, IDENTITY_LABEL)


def identity_public_key(seed: bytes) -> bytes:
    return ref.public_key(identity_signing_seed(seed))


def recovery_passphrase(seed: bytes) -> str:
    """The passphrase of Matrix secret storage: base64url of 32 derived bytes, 43 characters."""
    if len(seed) != SEED_BYTES:
        raise ValueError("a seed has 16 bytes")
    return ref.b64url(hkdf_sha256(seed, RECOVERY_LABEL))


# ---------------------------------------------------------------------------
# Identity declarations, rotation statements and the rotation chain

DECLARATION_CTX = "usir:identity-declaration:v1"
ROTATION_CTX = "usir:key-rotation:v1"
PROOF_CTX = "usir:key-rotation-proof:v1"
LOGIN_CTX = "usir:key-login:v1"
REAUTH_CTX = "usir:key-reauth:v1"
MAX_CHAIN = 64
MAX_TS = 2**53 - 1
MAX_DEPTH = 128
DAY_MS = 86_400_000

DECLARATION_FIELDS = frozenset(
    {"v", "ctx", "root_key", "current_key", "chain", "user_id", "cross_signing_master_key", "ts", "master_sig", "sig"}
)
#: The cross-signing master key's signature of a declaration, inside `sig`.
MASTER_SIG_FIELD = "master_sig"
DECLARATION_OPTIONAL = frozenset({"ext"})
ROTATION_FIELDS = frozenset({"v", "ctx", "prev_key", "new_key", "ts", "sig"})
PROOF_FIELDS = frozenset({"v", "ctx", "server_name", "rotation", "ts", "sig"})
LOGIN_FIELDS = frozenset({"v", "ctx", "server_name", "challenge", "ts", "sig"})
REAUTH_FIELDS = frozenset({"v", "ctx", "server_name", "reauth_id", "purpose", "ts", "sig"})


class _NotJson:
    """What parse_text gives for text that does not parse within the limits."""

    def __repr__(self) -> str:
        return "NOT_JSON"


NOT_JSON = _NotJson()


def _depth_ok(value: Any, level: int = 1) -> bool:
    """Objects and arrays nest at most MAX_DEPTH levels, the outermost being level 1."""
    if isinstance(value, dict):
        return level <= MAX_DEPTH and all(_depth_ok(item, level + 1) for item in value.values())
    if isinstance(value, list):
        return level <= MAX_DEPTH and all(_depth_ok(item, level + 1) for item in value)
    return True


def within_limits(value: Any) -> bool:
    """Whether canonical JSON can encode value (signing.md): no floats, safe integers,
    valid Unicode, at most 128 levels of nesting."""
    try:
        ref._check(value)
    except ref.CanonicalJsonError:
        return False
    return _depth_ok(value)


def parse_text(text: str) -> Any:
    """JSON text read strictly (signing.md), or NOT_JSON."""
    try:
        value = ref.parse_json(text)
    except (ValueError, RecursionError):
        # Also Python's limit on the digits of an integer, which is out of range anyway.
        return NOT_JSON
    return value if within_limits(value) else NOT_JSON


def _newer_version(value: Any) -> bool:
    return _is_int(value) and value > 1


def rotation_day(ts: int) -> int:
    """The ts of a rotation statement: midnight UTC of the day of ts."""
    return ts - ts % DAY_MS


def rotation_statement(prev_signing_seed: bytes, new_key: bytes, ts: int) -> dict[str, Any]:
    """ts is written as midnight UTC of its day, as identity.md asks."""
    statement = {
        "v": 1,
        "ctx": ROTATION_CTX,
        "prev_key": ref.b64url(ref.public_key(prev_signing_seed)),
        "new_key": ref.b64url(new_key),
        "ts": rotation_day(ts),
    }
    return ref.sign(statement, prev_signing_seed)


def master_signing_input(obj: dict[str, Any]) -> bytes:
    """What the master key signs: the canonical JSON of the declaration without sig and master_sig."""
    return ref.canonical_json({k: v for k, v in obj.items() if k not in (ref.SIG_FIELD, MASTER_SIG_FIELD)})


def sign_master(obj: dict[str, Any], master_signing_seed: bytes) -> dict[str, Any]:
    """A copy of a declaration with master_sig set (sig, which covers it, comes after)."""
    signature = nacl.signing.SigningKey(master_signing_seed).sign(master_signing_input(obj)).signature
    return {**obj, MASTER_SIG_FIELD: ref.b64url(signature)}


def master_sig_ok(obj: dict[str, Any], master_key: bytes) -> bool:
    try:
        sig = ref.b64url_decode(obj[MASTER_SIG_FIELD])
        nacl.signing.VerifyKey(master_key).verify(master_signing_input(obj), sig)
    except (nacl.exceptions.BadSignatureError, nacl.exceptions.CryptoError, ValueError, TypeError):
        return False
    return True


def declaration(
    current_signing_seed: bytes,
    root_key: bytes,
    chain: list[dict[str, Any]],
    server_name: str,
    master_signing_seed: bytes,
    ts: int,
) -> dict[str, Any]:
    """Signed by the master key first (master_sig), then by the current key (sig)."""
    obj = {
        "v": 1,
        "ctx": DECLARATION_CTX,
        "root_key": ref.b64url(root_key),
        "current_key": ref.b64url(ref.public_key(current_signing_seed)),
        "chain": chain,
        "user_id": ref.user_id(ref.key_localpart(root_key), server_name),
        "cross_signing_master_key": ref.b64url(ref.public_key(master_signing_seed)),
        "ts": ts,
    }
    return ref.sign(sign_master(obj, master_signing_seed), current_signing_seed)


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _ts_ok(value: Any) -> bool:
    return _is_int(value) and 0 <= value <= MAX_TS


def _key(value: Any) -> bytes | None:
    """A 32-byte key in base64url, or None."""
    if not isinstance(value, str):
        return None
    try:
        key = ref.b64url_decode(value)
    except ValueError:
        return None
    return key if len(key) == 32 else None


def _sig_ok(value: Any) -> bool:
    if not isinstance(value, str):
        return False
    try:
        return len(ref.b64url_decode(value)) == 64
    except ValueError:
        return False


def _rotation_shape_ok(obj: Any) -> bool:
    """Everything of a rotation statement but its ctx value and its signature."""
    if not isinstance(obj, dict) or set(obj) != ROTATION_FIELDS:
        return False
    prev_key, new_key = _key(obj["prev_key"]), _key(obj["new_key"])
    return (
        _is_int(obj["v"])
        and obj["v"] == 1
        and isinstance(obj["ctx"], str)
        and prev_key is not None
        and new_key is not None
        and prev_key != new_key
        and _ts_ok(obj["ts"])
        and isinstance(obj["sig"], str)
    )


def verify_rotation(obj: Any) -> str:
    """"valid" or the reason code why a single rotation statement is rejected."""
    if not isinstance(obj, dict) or not within_limits(obj):
        return "malformed"
    if obj.get("ctx") != ROTATION_CTX:
        return "wrong_ctx"
    if _newer_version(obj.get("v")):
        return "unsupported_version"
    if not _rotation_shape_ok(obj):
        return "malformed"
    if not _sig_ok(obj["sig"]):
        return "bad_sig_encoding"
    prev_key = _key(obj["prev_key"])
    assert prev_key is not None
    if ref.verify(obj, ROTATION_CTX, prev_key) != "valid":
        return "bad_signature"
    return "valid"


def _chain_shape(chain: list[Any]) -> str | None:
    """Step 6 of a declaration, and its length: None when the shape is right, else the reason code."""
    if len(chain) > MAX_CHAIN:
        return "chain_too_long"
    for item in chain:
        if not isinstance(item, dict):
            return "malformed"
        if _newer_version(item.get("v")):
            return "unsupported_version"
        if not _rotation_shape_ok(item):
            return "malformed"
    return None


def _declaration_shape(obj: dict[str, Any]) -> str | None:
    """None when the shape is right, else the reason code."""
    if not DECLARATION_FIELDS <= set(obj) <= DECLARATION_FIELDS | DECLARATION_OPTIONAL:
        return "malformed"
    if "ext" in obj and not isinstance(obj["ext"], dict):
        return "malformed"
    if not (_is_int(obj["v"]) and obj["v"] == 1):
        return "malformed"
    if _key(obj["root_key"]) is None or _key(obj["current_key"]) is None:
        return "malformed"
    if _key(obj["cross_signing_master_key"]) is None:
        return "malformed"
    if not isinstance(obj["user_id"], str):
        return "malformed"
    try:
        parsed = ref.parse_account_id(obj["user_id"])
    except ValueError:
        return "malformed"
    # The whole text must be the account ID: Python's "$" would also allow a final newline.
    if parsed["kind"] != "key" or obj["user_id"] != f"@k{parsed['id_part']}:{parsed['server_name']}":
        return "malformed"
    # In lower case (account-id.md), which usir_ref.py does not check yet.
    if not server_name_ok(parsed["server_name"]):
        return "malformed"
    if not _ts_ok(obj["ts"]) or not isinstance(obj["sig"], str) or not isinstance(obj[MASTER_SIG_FIELD], str):
        return "malformed"
    if not isinstance(obj["chain"], list):
        return "malformed"
    return _chain_shape(obj["chain"])


def declaration_keys(obj: dict[str, Any]) -> list[bytes]:
    """The keys of a verified declaration's chain: the root key, then each new key."""
    keys = [_key(obj["root_key"])]
    keys.extend(_key(item["new_key"]) for item in obj["chain"])
    return [k for k in keys if k is not None]


def _follow_chain(root_key: bytes, chain: list[dict[str, Any]]) -> tuple[str, list[bytes]]:
    """Step 10: "valid" and the keys from the root key on, or the reason code."""
    keys = [root_key]
    for item in chain:
        prev_key, new_key = _key(item["prev_key"]), _key(item["new_key"])
        assert prev_key is not None and new_key is not None
        if prev_key != keys[-1]:
            return "chain_broken", keys
        if new_key in keys:
            return "chain_repeats_key", keys
        if ref.verify(item, ROTATION_CTX, prev_key) != "valid":
            return "chain_bad_signature", keys
        keys.append(new_key)
    return "valid", keys


def _verify_signed_by_current(obj: Any, expected_user_id: str) -> tuple[str, list[bytes]]:
    """Steps 1 to 12, without the cross-signing master key: "valid" and the keys of the chain, or the reason code."""
    if not isinstance(obj, dict) or not within_limits(obj):
        return "malformed", []
    if obj.get("ctx") != DECLARATION_CTX:
        return "wrong_ctx", []
    if _newer_version(obj.get("v")):
        return "unsupported_version", []
    shape = _declaration_shape(obj)
    if shape is not None:
        return shape, []
    if not _sig_ok(obj["sig"]) or not _sig_ok(obj[MASTER_SIG_FIELD]):
        return "bad_sig_encoding", []
    if obj["user_id"] != expected_user_id:
        return "user_id_mismatch", []
    root_key = _key(obj["root_key"])
    current_key = _key(obj["current_key"])
    assert root_key is not None and current_key is not None
    if ref.parse_account_id(obj["user_id"])["id_part"] != ref.key_localpart(root_key)[1:]:
        return "root_key_mismatch", []
    result, keys = _follow_chain(root_key, obj["chain"])
    if result != "valid":
        return result, []
    if keys[-1] != current_key:
        return "chain_broken", []
    if ref.verify(obj, DECLARATION_CTX, current_key) != "valid":
        return "bad_signature", []
    return "valid", keys


def verify_declaration(obj: Any, expected_user_id: str, actual_master_key: bytes) -> str:
    """"valid" or the reason code, in the order of identity.md."""
    result, _ = _verify_signed_by_current(obj, expected_user_id)
    if result != "valid":
        return result
    master_key = _key(obj["cross_signing_master_key"])
    assert master_key is not None
    if not master_sig_ok(obj, master_key):
        return "bad_master_sig"
    if master_key != actual_master_key:
        return "master_key_mismatch"
    return "valid"


def verify_declaration_text(text: str, expected_user_id: str, actual_master_key: bytes) -> str:
    """verify_declaration for JSON text: a text that does not parse within the limits is malformed."""
    obj = parse_text(text)
    if obj is NOT_JSON:
        return "malformed"
    return verify_declaration(obj, expected_user_id, actual_master_key)


# ---------------------------------------------------------------------------
# A device's own chain: the two secrets, and the account's declaration

#: The secrets of Matrix secret storage that hold the chain, under the current seed's key.
IDENTITY_CHAIN_SECRET = "org.usir.identity_chain"
KEY_ROTATION_SECRET = "org.usir.key_rotation"
IDENTITY_CHAIN_FIELDS = frozenset({"v", "chain"})
KEY_ROTATION_FIELDS = frozenset({"v", "chain", "backups"})
MAX_OLD_BACKUPS = 8


def matrix_key(value: Any) -> bytes | None:
    """32 bytes as Matrix writes private keys: standard base64, read with or without padding; or None."""
    if not isinstance(value, str):
        return None
    unpadded = value[:-1] if len(value) == 44 and value.endswith("=") else value
    if len(unpadded) != 43 or not re.fullmatch(r"[A-Za-z0-9+/]+", unpadded):
        return None
    decoded = base64.b64decode(unpadded + "=")
    # Python drops the unused low bits; written otherwise than its bytes encode, it is refused.
    return decoded if base64.b64encode(decoded).decode() == unpadded + "=" else None


def _own_chain(chain: list[Any], user_id: str, current_key: bytes) -> tuple[str, list[bytes]]:
    """Steps 4 to 7: "valid" and the keys from the root key on, or the reason code."""
    shape = _chain_shape(chain)
    if shape is not None:
        return shape, []
    root_key = _key(chain[0]["prev_key"])
    assert root_key is not None
    if ref.parse_account_id(user_id)["id_part"] != ref.key_localpart(root_key)[1:]:
        return "root_key_mismatch", []
    result, keys = _follow_chain(root_key, chain)
    if result != "valid":
        return result, []
    return ("valid", keys) if keys[-1] == current_key else ("chain_broken", [])


def _secret(text: str, fields: frozenset[str]) -> tuple[str, dict[str, Any]]:
    """Steps 1 to 3 without the backups: "valid" and the object, or the reason code."""
    obj = parse_text(text)
    if not isinstance(obj, dict):
        return "malformed", {}
    if _newer_version(obj.get("v")):
        return "unsupported_version", {}
    if set(obj) != fields or not (_is_int(obj["v"]) and obj["v"] == 1):
        return "malformed", {}
    if not isinstance(obj["chain"], list) or not obj["chain"]:
        return "malformed", {}
    return "valid", obj


def read_identity_chain(text: str, user_id: str, current_key: bytes) -> tuple[str, list[bytes]]:
    """The secret org.usir.identity_chain: "valid" and the keys of the chain, or the reason code."""
    result, obj = _secret(text, IDENTITY_CHAIN_FIELDS)
    return _own_chain(obj["chain"], user_id, current_key) if result == "valid" else (result, [])


def read_key_rotation(
    text: str, user_id: str, current_key: bytes
) -> tuple[str, list[bytes], list[tuple[str, bytes]]]:
    """The secret org.usir.key_rotation: "valid", the keys of the chain and the old backups, or the reason code."""
    result, obj = _secret(text, KEY_ROTATION_FIELDS)
    if result != "valid":
        return result, [], []
    items = obj["backups"]
    if not isinstance(items, list) or len(items) > MAX_OLD_BACKUPS:
        return "malformed", [], []
    backups = []
    for item in items:
        if not isinstance(item, dict) or set(item) != {"version", "key"}:
            return "malformed", [], []
        key = matrix_key(item["key"])
        if not isinstance(item["version"], str) or not item["version"] or key is None:
            return "malformed", [], []
        backups.append((item["version"], key))
    result, keys = _own_chain(obj["chain"], user_id, current_key)
    return (result, keys, backups) if result == "valid" else (result, [], [])


def chain_from_declaration(obj: Any, user_id: str, current_key: bytes) -> tuple[str, list[bytes]]:
    """The own chain in the account's declaration: "valid" and its keys, or the reason code. What the
    declaration says about the cross-signing master key does not matter here."""
    result, keys = _verify_signed_by_current(obj, user_id)
    if result != "valid":
        return result, []
    return ("valid", keys) if keys[-1] == current_key else ("chain_broken", [])


def compare_chains(known: list[bytes] | None, seen: list[bytes]) -> str:
    """How a verified declaration's chain relates to the longest one known for its root ID."""
    if known is None:
        return "new"
    if seen == known:
        return "same"
    if len(seen) > len(known) and seen[: len(known)] == known:
        return "extended"
    if len(seen) < len(known) and known[: len(seen)] == seen:
        return "shorter"
    return "forked"


# ---------------------------------------------------------------------------
# Key-login signatures

CHALLENGE_BYTES = 32
MAX_SKEW_MS = 10 * 60 * 1000


def key_login(signing_seed: bytes, server_name: str, challenge: bytes, ts: int) -> dict[str, Any]:
    obj = {"v": 1, "ctx": LOGIN_CTX, "server_name": server_name, "challenge": ref.b64url(challenge), "ts": ts}
    return ref.sign(obj, signing_seed)


def verify_key_login(obj: Any, public_key: bytes, server_name: str, challenge: bytes, now_ms: int) -> str:
    """"valid" or the reason code; the server answers every reason with one error code."""
    if not isinstance(obj, dict) or not within_limits(obj):
        return "malformed"
    if obj.get("ctx") != LOGIN_CTX:
        return "wrong_ctx"
    if _newer_version(obj.get("v")):
        return "unsupported_version"
    if set(obj) != LOGIN_FIELDS or not (_is_int(obj["v"]) and obj["v"] == 1):
        return "malformed"
    if not isinstance(obj["server_name"], str) or not _ts_ok(obj["ts"]) or not isinstance(obj["sig"], str):
        return "malformed"
    if not isinstance(obj["challenge"], str):
        return "malformed"
    try:
        signed_challenge = ref.b64url_decode(obj["challenge"])
    except ValueError:
        return "malformed"
    if len(signed_challenge) != CHALLENGE_BYTES:
        return "malformed"
    if not _sig_ok(obj["sig"]):
        return "bad_sig_encoding"
    if ref.verify(obj, LOGIN_CTX, public_key) != "valid":
        return "bad_signature"
    if obj["server_name"] != server_name:
        return "wrong_server"
    if signed_challenge != challenge:
        return "wrong_challenge"
    if abs(obj["ts"] - now_ms) > MAX_SKEW_MS:
        return "ts_out_of_range"
    return "valid"


def _bytes32(value: Any) -> bytes | None:
    """32 bytes in strict base64url, or None."""
    if not isinstance(value, str):
        return None
    try:
        decoded = ref.b64url_decode(value)
    except ValueError:
        return None
    return decoded if len(decoded) == CHALLENGE_BYTES else None


# ---------------------------------------------------------------------------
# Second verifications

REAUTH_PURPOSES = ("matrix_uia", "deactivate")


def key_reauth(signing_seed: bytes, server_name: str, reauth_id: bytes, purpose: str, ts: int) -> dict[str, Any]:
    obj = {
        "v": 1,
        "ctx": REAUTH_CTX,
        "server_name": server_name,
        "reauth_id": ref.b64url(reauth_id),
        "purpose": purpose,
        "ts": ts,
    }
    return ref.sign(obj, signing_seed)


def verify_key_reauth(
    obj: Any, public_key: bytes, server_name: str, reauth_id: bytes, purpose: str, now_ms: int
) -> str:
    """"valid" or the reason code, in the order of identity.md."""
    if not isinstance(obj, dict) or not within_limits(obj):
        return "malformed"
    if obj.get("ctx") != REAUTH_CTX:
        return "wrong_ctx"
    if _newer_version(obj.get("v")):
        return "unsupported_version"
    if set(obj) != REAUTH_FIELDS or not (_is_int(obj["v"]) and obj["v"] == 1):
        return "malformed"
    signed_id = _bytes32(obj["reauth_id"])
    if (
        not isinstance(obj["server_name"], str)
        or signed_id is None
        or not isinstance(obj["purpose"], str)
        or not _ts_ok(obj["ts"])
        or not isinstance(obj["sig"], str)
    ):
        return "malformed"
    if not _sig_ok(obj["sig"]):
        return "bad_sig_encoding"
    if ref.verify(obj, REAUTH_CTX, public_key) != "valid":
        return "bad_signature"
    if obj["server_name"] != server_name:
        return "wrong_server"
    if signed_id != reauth_id:
        return "wrong_reauth_id"
    if obj["purpose"] != purpose:
        return "wrong_purpose"
    if abs(obj["ts"] - now_ms) > MAX_SKEW_MS:
        return "ts_out_of_range"
    return "valid"


# ---------------------------------------------------------------------------
# Proof of possession of a new key

def rotation_proof(new_signing_seed: bytes, rotation: dict[str, Any], server_name: str, ts: int) -> dict[str, Any]:
    obj = {"v": 1, "ctx": PROOF_CTX, "server_name": server_name, "rotation": rotation, "ts": ts}
    return ref.sign(obj, new_signing_seed)


def verify_rotation_proof(obj: Any, server_name: str, current_key: bytes, now_ms: int) -> str:
    """"valid" or the reason code, in the order of identity.md. The server's own
    bookkeeping (keys it knows, a full chain) comes after these checks."""
    if not isinstance(obj, dict) or not within_limits(obj):
        return "malformed"
    if obj.get("ctx") != PROOF_CTX:
        return "wrong_ctx"
    if _newer_version(obj.get("v")):
        return "unsupported_version"
    if set(obj) != PROOF_FIELDS or not (_is_int(obj["v"]) and obj["v"] == 1):
        return "malformed"
    if (
        not isinstance(obj["server_name"], str)
        or not isinstance(obj["rotation"], dict)
        or not _ts_ok(obj["ts"])
        or not isinstance(obj["sig"], str)
    ):
        return "malformed"
    rotation = obj["rotation"]
    if verify_rotation(rotation) != "valid":
        return "bad_rotation"
    if not _sig_ok(obj["sig"]):
        return "bad_sig_encoding"
    new_key = _key(rotation["new_key"])
    assert new_key is not None
    if ref.verify(obj, PROOF_CTX, new_key) != "valid":
        return "bad_signature"
    if obj["server_name"] != server_name:
        return "wrong_server"
    if _key(rotation["prev_key"]) != current_key:
        return "wrong_prev_key"
    if abs(obj["ts"] - now_ms) > MAX_SKEW_MS:
        return "ts_out_of_range"
    return "valid"


# ---------------------------------------------------------------------------
# Third-party second verifications (contracts/formats/oidc-nonce.md)

OIDC_REAUTH_LABEL = b"usir:oidc-reauth:v1"


# A server name by account-id.md, in lower case: what the app signs and puts in nonces.
_SERVER_NAME_RE = re.compile(r"([a-z0-9.-]+|\[[0-9a-f:.]+\])(:[0-9]{1,5})?")


def server_name_ok(server_name: str) -> bool:
    return len(server_name) <= 255 and _SERVER_NAME_RE.fullmatch(server_name) is not None


def oidc_reauth_nonce_preimage(reauth_id: bytes, server_name: str) -> bytes:
    if len(reauth_id) != CHALLENGE_BYTES:
        raise ValueError("a reauth_id has 32 bytes")
    if not server_name_ok(server_name):
        raise ValueError("invalid_server_name")
    return OIDC_REAUTH_LABEL + reauth_id + server_name.encode("utf-8")


def oidc_reauth_nonce(reauth_id: bytes, server_name: str) -> str:
    return ref.b64url(hashlib.sha256(oidc_reauth_nonce_preimage(reauth_id, server_name)).digest())
