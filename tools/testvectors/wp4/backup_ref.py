# SPDX-License-Identifier: AGPL-3.0-only
"""Reference implementation of backup files, usir-backup-v1.

contracts/formats/backup.md, in three layers. The file: Argon2id (libsodium's, through
PyNaCl) turns the password into a key, HKDF-SHA256 that key into the key of the body and
a check value, and ChaCha20-Poly1305 encrypts the body in chunks of 64 KiB. The body: a
tar file in the one way the format allows. Its items: the manifest, the identity's seed
and chain, the secrets, room keys and the archive, as JSON, and then the pictures, voice
messages and files.

open_file(), read_tar() and read_body() raise BackupError with the reason code of the
first fault, in the order in which a reader comes across them.
"""

from __future__ import annotations

import hashlib
import hmac
import json
import re
import struct
import unicodedata
from typing import Any

import nacl.pwhash.argon2id
from nacl.bindings import (
    crypto_aead_chacha20poly1305_ietf_decrypt,
    crypto_aead_chacha20poly1305_ietf_encrypt,
)
from nacl.exceptions import CryptoError

import usir_ref as ref
from wp4 import identity_ref as idref
from wp4.sealed_ref import hkdf_sha256

FORMAT_PREFIX = b"usir-backup-v"
MAGIC = b"usir-backup-v1\n"
BODY_LABEL = b"usir-backup-v1:body"
CHECK_LABEL = b"usir-backup-v1:check"
SALT_BYTES = 16
CHECK_BYTES = 32
HEADER_BYTES = len(MAGIC) + 4 + 4 + SALT_BYTES + CHECK_BYTES
CHUNK_BYTES = 65536
TAG_BYTES = 16

# Argon2id: what an export uses, and what a reader accepts.
MEMORY_KIB, PASSES = 131072, 3
MIN_MEMORY_KIB, MAX_MEMORY_KIB = 19456, 524288
MIN_PASSES = 2
MAX_WORK = 2097152
MIN_PASSWORD_CHARS = 12

# The White_Space property of Unicode. str.strip() without arguments also strips U+001C
# to U+001F, which do not have it.
WHITE_SPACE = "".join(
    map(
        chr,
        [*range(0x09, 0x0E), 0x20, 0x85, 0xA0, 0x1680, *range(0x2000, 0x200B), 0x2028, 0x2029, 0x202F, 0x205F, 0x3000],
    )
)


class BackupError(ValueError):
    """The argument is the reason code."""


# ---------------------------------------------------------------------------
# The password and the keys


def password_for_export(text: str) -> str:
    """What an export says to a normalized password: `fine`, `too_short` or `too_simple`."""
    if len(text) < MIN_PASSWORD_CHARS:
        return "too_short"
    digits_only = all(unicodedata.category(character).startswith("N") for character in text)
    return "too_simple" if digits_only or len(set(text)) <= 2 else "fine"


def normalize_password(text: str) -> str:
    """NFKC, then without white space at both ends. NFKC first: it turns the wide space of
    an input method into an ordinary one."""
    return unicodedata.normalize("NFKC", text).strip(WHITE_SPACE)


def argon2id(password: str, salt: bytes, memory_kib: int, passes: int) -> bytes:
    """K of the format: Argon2id v0x13 with one lane and 32 bytes of output."""
    return nacl.pwhash.argon2id.kdf(
        32,
        normalize_password(password).encode("utf-8"),
        salt,
        opslimit=passes,
        memlimit=memory_kib * 1024,
    )


def body_key(k: bytes) -> bytes:
    return hkdf_sha256(k, BODY_LABEL, 32)


def check_value(k: bytes, start: bytes) -> bytes:
    """`start` is the header up to the check value."""
    assert len(start) == HEADER_BYTES - CHECK_BYTES
    return hkdf_sha256(k, CHECK_LABEL + start, CHECK_BYTES)


def header_start(salt: bytes, memory_kib: int, passes: int) -> bytes:
    assert len(salt) == SALT_BYTES
    return MAGIC + struct.pack(">II", memory_kib, passes) + salt


# ---------------------------------------------------------------------------
# The file


def chunk_nonce(index: int, last: bool) -> bytes:
    return index.to_bytes(11, "big") + bytes([last])


def seal_chunk(key: bytes, index: int, last: bool, chunk: bytes) -> bytes:
    return crypto_aead_chacha20poly1305_ietf_encrypt(chunk, None, chunk_nonce(index, last), key)


def seal_chunks(key: bytes, body: bytes) -> bytes:
    if not body:
        raise ValueError("a body is never empty")
    chunks = [body[i : i + CHUNK_BYTES] for i in range(0, len(body), CHUNK_BYTES)]
    return b"".join(seal_chunk(key, i, i == len(chunks) - 1, chunk) for i, chunk in enumerate(chunks))


def seal_file(password: str, salt: bytes, memory_kib: int, passes: int, body: bytes) -> bytes:
    k = argon2id(password, salt, memory_kib, passes)
    start = header_start(salt, memory_kib, passes)
    return start + check_value(k, start) + seal_chunks(body_key(k), body)


def params_ok(memory_kib: int, passes: int) -> bool:
    return (
        MIN_MEMORY_KIB <= memory_kib <= MAX_MEMORY_KIB and passes >= MIN_PASSES and memory_kib * passes <= MAX_WORK
    )


def open_file(password: str, data: bytes) -> bytes:
    """The body of a backup file."""
    if not data.startswith(FORMAT_PREFIX):
        raise BackupError("not_a_backup")
    if not data.startswith(MAGIC):
        raise BackupError("newer_format")
    if len(data) < HEADER_BYTES:
        raise BackupError("damaged")
    start, check = data[: HEADER_BYTES - CHECK_BYTES], data[HEADER_BYTES - CHECK_BYTES : HEADER_BYTES]
    memory_kib, passes = struct.unpack(">II", start[len(MAGIC) : len(MAGIC) + 8])
    if not params_ok(memory_kib, passes):
        raise BackupError("bad_params")
    k = argon2id(password, start[-SALT_BYTES:], memory_kib, passes)
    if not hmac.compare_digest(check_value(k, start), check):
        raise BackupError("wrong_password")
    key, body, index, rest = body_key(k), b"", 0, data[HEADER_BYTES:]
    while True:
        last = len(rest) <= CHUNK_BYTES + TAG_BYTES
        sealed, rest = rest[: CHUNK_BYTES + TAG_BYTES], rest[CHUNK_BYTES + TAG_BYTES :]
        try:
            chunk = crypto_aead_chacha20poly1305_ietf_decrypt(sealed, None, chunk_nonce(index, last), key)
        except (CryptoError, ValueError) as e:  # ValueError: shorter than a tag
            raise BackupError("damaged") from e
        if not chunk:
            raise BackupError("damaged")
        body += chunk
        index += 1
        if last:
            return body


# ---------------------------------------------------------------------------
# The tar file

BLOCK = 512
NAME_BYTES = 100
MAX_SIZE = 8**11 - 1
NAME = re.compile(r"[a-z0-9][a-z0-9._-]*(/[a-z0-9][a-z0-9._-]*)*")


def name_ok(name: str) -> bool:
    return len(name) <= NAME_BYTES and NAME.fullmatch(name) is not None


def tar_header(name: str, size: int) -> bytes:
    block = bytearray(BLOCK)

    def put(offset: int, value: bytes) -> None:
        block[offset : offset + len(value)] = value

    put(0, name.encode("ascii"))
    put(100, b"0000600\0")
    put(108, b"0000000\0")
    put(116, b"0000000\0")
    put(124, b"%011o\0" % size)
    put(136, b"00000000000\0")
    put(148, b" " * 8)
    put(156, b"0")
    put(257, b"ustar\x0000")
    put(148, b"%06o\0 " % sum(block))
    return bytes(block)


def write_tar(items: list[tuple[str, bytes]]) -> bytes:
    out = b""
    for name, content in items:
        if not name_ok(name) or len(content) > MAX_SIZE:
            raise ValueError(f"not an item of a backup: {name!r}")
        out += tar_header(name, len(content)) + content + bytes(-len(content) % BLOCK)
    return out + bytes(2 * BLOCK)


def read_tar(data: bytes) -> list[tuple[str, bytes]]:
    items, at = [], 0

    def take(size: int) -> bytes:
        nonlocal at
        piece = data[at : at + size]
        if len(piece) < size:
            raise BackupError("malformed")
        at += size
        return piece

    while True:
        block = take(BLOCK)
        if block == bytes(BLOCK):
            if take(BLOCK) != bytes(BLOCK) or at != len(data):
                raise BackupError("malformed")
            return items
        try:
            name = block[:NAME_BYTES].rstrip(b"\0").decode("ascii")
            size = int(block[124:135].decode("ascii"), 8)
        except ValueError as e:
            raise BackupError("malformed") from e
        if not name_ok(name) or size < 0 or block != tar_header(name, size):
            raise BackupError("malformed")
        content = take(size)
        if any(take(-size % BLOCK)):
            raise BackupError("malformed")
        items.append((name, content))


# ---------------------------------------------------------------------------
# The items

VERSION = 1
MAX_ITEM_BYTES = 8 * 1024 * 1024
MAX_LINE_DEPTH = 127
LAST_DATE = 8_640_000_000_000_000
MANIFEST, IDENTITY, SECRETS = "manifest.json", "identity.json", "secrets.json"
LINES = re.compile(r"(room-keys|archive)/([0-9]{6})\.jsonl")
FILE = re.compile(r"attachments/([0-9]{9})(?:\.json|/([0-9]{6}))")
ORDER = [MANIFEST, IDENTITY, SECRETS, "room-keys", "archive", "attachments"]
KNOWN_SECRETS = {
    "m.cross_signing.master",
    "m.cross_signing.self_signing",
    "m.cross_signing.user_signing",
    "m.megolm_backup.v1",
    "org.usir.record_key",
}
ARCHIVE_KINDS = {"setting", "record", "conversation", "unread", "message"}
PIECE_BYTES = 1024 * 1024
MAX_FILE_BYTES = 2**53 - 1
ROLES = {"picture", "document", "voice", "small"}
# Why nobody vouches for the message of a file, the worst last.
UNPROVEN = [None, "doubt", "old_backup"]


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _object(content: bytes) -> dict[str, Any] | None:
    """One of the three small items: strict JSON, an object within the limits."""
    try:
        value = idref.parse_text(content.decode("utf-8"))
    except UnicodeDecodeError:
        return None
    return value if isinstance(value, dict) else None


def _read_manifest(content: bytes) -> dict[str, Any]:
    manifest = _object(content)
    if manifest is None:
        raise BackupError("malformed")
    version, user_id, created = (manifest.get(name) for name in ("v", "user_id", "created_ts"))
    if _is_int(version) and version > VERSION:
        raise BackupError("unsupported_version")
    if not (_is_int(version) and version == VERSION and _is_int(created) and 0 <= created <= LAST_DATE):
        raise BackupError("malformed")
    try:
        ref.parse_account_id(user_id if isinstance(user_id, str) else "")
    except ValueError as e:
        raise BackupError("malformed") from e
    return {"user_id": user_id, "created_ts": created}


def read_identity(content: bytes, user_id: str) -> str:
    """Whether the seed and the chain may be used: valid, or the reason code."""
    identity = _object(content)
    if identity is None or not isinstance(identity.get("chain"), list):
        return "malformed"
    try:
        seed = ref.b64url_decode(identity["seed"]) if isinstance(identity.get("seed"), str) else b""
    except ValueError:
        return "malformed"
    if len(seed) != idref.SEED_BYTES:
        return "malformed"
    current = idref.identity_public_key(seed)
    if identity["chain"]:
        return idref.own_chain(identity["chain"], user_id, current)[0]
    of_this_account = ref.parse_account_id(user_id)["id_part"] == ref.key_localpart(current)[1:]
    return "valid" if of_this_account else "root_key_mismatch"


def read_secrets(content: bytes) -> dict[str, str] | None:
    """The secrets by name, or None if the item is not used."""
    item = _object(content)
    if item is None:
        return None
    secrets, version = item.get("secrets"), item.get("key_backup_version", "none")
    if not isinstance(secrets, dict) or not all(isinstance(value, str) for value in secrets.values()):
        return None
    return secrets if isinstance(version, str) and version else None


def _not_json(name: str) -> Any:
    raise ValueError(f"{name} is not JSON")


def depth(value: Any) -> int:
    """How many arrays and objects are one inside the other."""
    inner = value.values() if isinstance(value, dict) else value if isinstance(value, list) else None
    return 0 if inner is None else 1 + max(map(depth, inner), default=0)


def read_object(text: bytes) -> dict[str, Any] | None:
    """An object as an ordinary parser reads it."""
    try:
        value = json.loads(text.decode("utf-8"), parse_constant=_not_json)
        return value if isinstance(value, dict) and depth(value) <= MAX_LINE_DEPTH else None
    except (ValueError, RecursionError):
        return None


def read_lines(content: bytes) -> list[dict[str, Any] | None]:
    """The objects of a .jsonl item, None where a line is not one."""
    lines = content.split(b"\n")
    if not lines[-1]:
        lines.pop()
    return [read_object(line) for line in lines]


class _Archive:
    """The lines of the archive: how many of each kind, and what was left out."""

    def __init__(self) -> None:
        self.kinds: dict[str, int] = {}
        self.unknown: set[str] = set()
        self.unreadable = 0
        self.conversation: str | None = None

    def _usable(self, kind: str, value: Any) -> bool:
        if not isinstance(value, dict):
            return False
        if kind == "conversation":
            if not isinstance(value.get("id"), str):
                return False
            self.conversation = value["id"]
        elif kind in ("unread", "message"):
            return self.conversation is not None and value.get("conversation") == self.conversation
        return True

    def add(self, line: dict[str, Any] | None) -> None:
        if line is None or len(line) != 1:
            self.unreadable += 1
            return
        [(kind, value)] = line.items()
        if kind not in ARCHIVE_KINDS:
            self.unknown.add(kind)
        elif self._usable(kind, value):
            self.kinds[kind] = self.kinds.get(kind, 0) + 1
        else:
            self.unreadable += 1


class _Files:
    """The pictures, voice messages and files: the whole ones, and what was left out."""

    def __init__(self) -> None:
        self.whole: list[dict[str, Any]] = []
        self.unknown: set[str] = set()
        self.unreadable = 0
        self._open: tuple[dict[str, Any], bytes] | None = None

    def describe(self, content: bytes) -> None:
        self.end()
        said = read_object(content) or {}
        role = said.get("role")
        if isinstance(role, str) and role not in ROLES:
            self.unknown.add(role)
            return
        texts = [said.get(name) for name in ("conversation", "message", "role")]
        event_id, unproven, size = said.get("event_id"), said.get("unproven"), said.get("size")
        if (
            all(isinstance(text, str) for text in texts)
            and all(text is None or isinstance(text, str) for text in (event_id, unproven))
            and _is_int(size)
            and 0 <= size <= MAX_FILE_BYTES
        ):
            fields = ("conversation", "message", "event_id", "role", "size")
            file = {name: said.get(name) for name in fields}
            self._open = ({**file, "unproven": unproven if unproven in UNPROVEN else UNPROVEN[-1]}, b"")
            self._look()
        else:
            self.unreadable += 1

    def piece(self, content: bytes) -> None:
        """The next one of the file; the pieces of one that is left out do not matter."""
        if self._open is None:
            return
        said, before = self._open
        expected = min(PIECE_BYTES, said["size"] - len(before))
        if expected == 0 or len(content) != expected:
            self.unreadable += 1
            self._open = None
            return
        self._open = (said, before + content)
        self._look()

    def _look(self) -> None:
        """A file is whole once it has all of its bytes, whatever comes after them."""
        assert self._open is not None
        said, content = self._open
        if len(content) == said["size"]:
            self.whole.append({**said, "sha256": hashlib.sha256(content).hexdigest()})

    def end(self) -> None:
        """No more pieces of the file come."""
        if self._open is not None and len(self._open[1]) < self._open[0]["size"]:
            self.unreadable += 1
        self._open = None


def _place(name: str) -> tuple[str, int, int | None] | None:
    """Which item it is, with its number and the number of a piece; None for one of a later version."""
    if match := LINES.fullmatch(name):
        return match[1], int(match[2]), None
    if match := FILE.fullmatch(name):
        return "attachments", int(match[1]), None if match[2] is None else int(match[2])
    return (name, 1, None) if name in (MANIFEST, IDENTITY, SECRETS) else None


def _follows(place: tuple[str, int, int | None], before: tuple[str, int, int | None]) -> bool:
    kind, number, piece = place
    if piece is not None:
        return before[:2] == (kind, number) and piece == (before[2] or 0) + 1
    if kind == before[0]:
        return number == before[1] + 1
    return ORDER.index(before[0]) < ORDER.index(kind) and number == 1


def read_items(items: list[tuple[str, bytes]]) -> dict[str, Any]:
    """What a reader takes from the items of a body, and what it leaves out."""
    if not items or items[0][0] != MANIFEST:
        raise BackupError("malformed")
    got: dict[str, Any] = {}
    identity: str | None = None
    secrets: dict[str, str] | None = {}
    room_keys: list[dict[str, Any] | None] = []
    archive, files = _Archive(), _Files()
    unknown = []
    before: tuple[str, int, int | None] | None = None
    for name, content in items:
        place = _place(name)
        if place is None:
            unknown.append(name)
            continue
        if (before is not None and not _follows(place, before)) or len(content) > MAX_ITEM_BYTES:
            raise BackupError("malformed")
        before = place
        kind = place[0]
        if kind == MANIFEST:
            got = _read_manifest(content)
        elif kind == IDENTITY:
            identity = read_identity(content, got["user_id"])
        elif kind == SECRETS:
            secrets = read_secrets(content)
        elif kind == "room-keys":
            room_keys += read_lines(content)
        elif kind == "archive":
            for line in read_lines(content):
                archive.add(line)
        elif place[2] is None:
            files.describe(content)
        else:
            files.piece(content)
    files.end()
    # The secrets of a key identity go with its seed: without a seed that is this account's,
    # nobody can tell who wrote them, or whether they are from before a rotation.
    goes_with_a_seed = identity is not None or ref.parse_account_id(got["user_id"])["kind"] == "key"
    if goes_with_a_seed and identity != "valid" and any(name == SECRETS for name, _ in items):
        secrets = None
    return {
        **got,
        "identity": identity,
        "secrets": None if secrets is None else sorted(secrets.keys() & KNOWN_SECRETS),
        "room_keys": sum(key is not None for key in room_keys),
        "archive": archive.kinds,
        "files": files.whole,
        "unknown": {
            "items": unknown,
            "secrets": sorted((secrets or {}).keys() - KNOWN_SECRETS),
            "archive": sorted(archive.unknown),
            "files": sorted(files.unknown),
        },
        "unreadable": {
            "room_keys": room_keys.count(None),
            "archive": archive.unreadable,
            "files": files.unreadable,
        },
    }


def read_body(body: bytes) -> dict[str, Any]:
    return read_items(read_tar(body))
