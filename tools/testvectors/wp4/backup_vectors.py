# SPDX-License-Identifier: AGPL-3.0-only
"""The cases of contracts/testvectors/backup/; generators.py lists the files.

Bytes are written as a list of pieces, so that the files stay short and a case can be
read: {"text": …} is UTF-8, {"hex": …, "times": n} repeats bytes, and {"base": [from, to]}
is a range of the file that the case names as its base. All passwords, seeds and keys are
public test values, never to be used for anything real.
"""

from __future__ import annotations

import base64
import hashlib
import re
from typing import Any

import usir_ref as ref
from generate import vector_file
from wp4 import backup_ref as bref
from wp4 import identity_ref as idref
from wp4 import sealed_ref as sref

SPEC = "contracts/formats/backup.md"
T0 = 1797465600000  # 2026-12-17T00:00:00Z
DAY = 86_400_000
SERVER = "hs1.usir.test"
REGULAR = f"@uaaaaaaaaaaaaaaaa:{SERVER}"
PASSWORD = "correct horse battery staple"
# The least a reader accepts: the cases that are not about the parameters use it.
LEAST = {"m_kib": bref.MIN_MEMORY_KIB, "t": bref.MIN_PASSES}

Items = list[tuple[str, bytes]]


def _test_bytes(label: str, size: int) -> bytes:
    return hashlib.shake_256(f"usir test vector: {label}".encode()).digest(size)


_RUN = re.compile(rb"(.)\1{15,}", re.DOTALL)


def pieces(data: bytes) -> list[dict[str, Any]]:
    """data as pieces: runs of a byte, text, and hex for the rest."""
    out: list[dict[str, Any]] = []

    def add(part: bytes) -> None:
        if not part:
            return
        try:
            text = part.decode("utf-8")
        except UnicodeDecodeError:
            text = None
        if text is not None and all(c.isprintable() or c in "\0\n" for c in text):
            out.append({"text": text})
        else:
            out.append({"hex": part.hex()})

    at = 0
    for run in _RUN.finditer(data):
        add(data[at : run.start()])
        out.append({"hex": run[1].hex(), "times": run.end() - run.start()})
        at = run.end()
    add(data[at:])
    return out


def _case(case_id: str, note: str | None = None, **fields: Any) -> dict[str, Any]:
    return {"id": case_id, **({"note": note} if note else {}), **fields}


# ---------------------------------------------------------------------------
# backup/password.json


def backup_password() -> dict[str, Any]:
    normalize = []
    for case_id, password, note in [
        ("ascii", PASSWORD, None),
        ("space-around", f" \t{PASSWORD}\r\n", None),
        ("space-inside", "correct  horse battery", "Only the ends are trimmed."),
        ("full-width", "ｃｏｒｒｅｃｔ　ｈｏｒｓｅ－１２３", "As an input method for Chinese may type it."),
        ("ideographic-space-around", "　正确的马　电池订书钉一二三　", "U+3000 becomes an ordinary space first."),
        ("composed", "motde passé 12", None),
        ("decomposed", "motde passe\u0301 12", "The same password as composed."),
        ("two-marks", "\u1e9b\u0323 password", None),
        ("ligature", "\ufb01ne password", None),
        ("half-width-katakana", "ﾊﾟｽﾜｰﾄﾞ-123456", None),
        ("hangul-jamo", "\u1112\u1161\u11ab\u1100\u1173\u11af password", None),
        ("no-break-space", "\u00a0pass\u00a0word 12\u202f", None),
        ("next-line-and-separators", "\u0085\u2028password 1234\u2029\u1680", "White_Space that NFKC leaves alone."),
        ("unit-separator", "\u001fpassword 1234\u001c", "Not White_Space, though some libraries strip it."),
        ("zero-width-space", "\u200bpassword 1234\ufeff", "Not White_Space either."),
        ("scalar-values", "👩\u200d💻👩\u200d💻👩\u200d💻👩\u200d💻", "Twelve scalar values, four pictures."),
        ("eleven", "password-12", "Too short for an export; a reader does not look at the length."),
        ("twelve", "password-123", None),
        ("eleven-and-spaces", " password-12 ", "Counted after trimming."),
        ("digits-only", "202612230930", "Digits only are too simple for an export, however many."),
        ("full-width-digits", "２０２６１２２３０９３０", "Digits as well, once normalized."),
        ("arabic-digits", "٢٠٢٦١٢٢٣٠٩٣٠", "Digits of every script count, General_Category N."),
        ("digits-and-a-letter", "202612230930a", None),
        ("digits-and-a-space", "20261223 0930", "Not digits only: the rule goes by the characters."),
        ("one-character", "aaaaaaaaaaaaaaaa", None),
        ("two-characters", "abababababab", None),
        ("two-chinese-characters", "学习学习学习学习学习学习", None),
        ("three-characters", "abababababac", None),
        ("only-space", " \u3000\n", None),
    ]:
        text = bref.normalize_password(password)
        normalize.append(
            _case(
                case_id,
                note,
                password=password,
                normalized=text,
                utf8_hex=text.encode("utf-8").hex(),
                chars=len(text),
                for_export=bref.password_for_export(text),
            )
        )
    derive = []
    for case_id, password, memory_kib, passes, note in [
        ("least", PASSWORD, bref.MIN_MEMORY_KIB, bref.MIN_PASSES, "The least a reader accepts."),
        ("export", PASSWORD, bref.MEMORY_KIB, bref.PASSES, "What an export uses."),
        ("normalized", "　ｃｏｒｒｅｃｔ horse battery staple\n", bref.MIN_MEMORY_KIB, bref.MIN_PASSES,
         "The key of least: the password is normalized first, and the salt is the same."),
        ("more-passes", PASSWORD, bref.MIN_MEMORY_KIB, 3, None),
        ("chinese", "正确的马电池订书钉一二三", 20000, 2, "The memory need not be a power of two."),
        ("empty", "", bref.MIN_MEMORY_KIB, bref.MIN_PASSES, "A reader derives a key from any password."),
    ]:
        salt = bytes(range(16)) if case_id in ("least", "normalized") else _test_bytes(f"backup salt {case_id}", 16)
        k = bref.argon2id(password, salt, memory_kib, passes)
        start = bref.header_start(salt, memory_kib, passes)
        derive.append(
            _case(
                case_id,
                note,
                password=password,
                salt_hex=salt.hex(),
                m_kib=memory_kib,
                t=passes,
                argon2id_hex=k.hex(),
                body_key_hex=bref.body_key(k).hex(),
                header_start_hex=start.hex(),
                check_hex=bref.check_value(k, start).hex(),
            )
        )
    return vector_file(
        "backup/password",
        SPEC,
        "The password of a backup file. normalize: NFKC and trimming, the UTF-8 bytes that Argon2id gets, the "
        "length in Unicode scalar values and what an export says to it: fine, too_short, or too_simple for digits "
        "only and for one or two different characters. derive: Argon2id v0x13 with one lane and 32 bytes of output, "
        "the key of the body and the check value that HKDF-SHA256 makes from it, and the first 39 bytes of the "
        "header.",
        normalize=normalize,
        derive=derive,
    )


# ---------------------------------------------------------------------------
# backup/tar.json


def _header(name: bytes, size: int, *changes: tuple[int, bytes], checksum: bytes | None = None) -> bytes:
    """A header with some bytes changed and the checksum worked out again."""
    block = bytearray(bref.tar_header("a", size))
    block[: bref.NAME_BYTES] = name.ljust(bref.NAME_BYTES, b"\0")
    for offset, value in changes:
        block[offset : offset + len(value)] = value
    block[148:156] = b" " * 8
    block[148:156] = b"%06o\0 " % sum(block) if checksum is None else checksum
    return bytes(block)


def backup_tar() -> dict[str, Any]:
    text = b'{"v":1}\n'
    end = bytes(2 * bref.BLOCK)
    good = bref.tar_header("one.json", len(text)) + text.ljust(512, b"\0")
    write = []
    for case_id, items, note in [
        ("nothing", [], "Only the two empty blocks at the end."),
        ("one", [("one.json", text)], None),
        ("two", [("one.json", text), ("some-dir/000001.jsonl", b"x" * 700)], None),
        ("empty-item", [("empty", b"")], None),
        ("whole-block", [("block", b"y" * 512)], "A multiple of 512 needs no padding."),
        ("longest-name", [("a" * 60 + "/" + "b" * 39, text)], "100 bytes, no zero byte after the name."),
        ("name-characters", [("0a.b_c-d/9/x..y", text)], None),
        ("same-name-twice", [("one.json", text), ("one.json", text)], "Not this layer's concern."),
    ]:
        data = bref.write_tar(items)
        assert bref.read_tar(data) == items
        write.append(
            _case(
                case_id,
                note,
                items=[{"name": name, "content": pieces(content)} for name, content in items],
                tar=pieces(data),
                size=len(data),
                sha256=hashlib.sha256(data).hexdigest(),
            )
        )

    def one(header: bytes) -> bytes:
        return header + text.ljust(512, b"\0") + end

    name = b"one.json"
    refuse = []
    for case_id, data, note in [
        ("empty-file", b"", None),
        ("no-end", good, None),
        ("one-end-block", good + bytes(512), None),
        ("one-end-block-then-an-item", good + bytes(512) + good + end, None),
        ("end-cut-short", (good + end)[:-1], None),
        ("byte-after-the-end", good + end + b"\0", None),
        ("block-after-the-end", good + end + bytes(512), None),
        ("padded-to-10240", (good + end).ljust(10240, b"\0"), "As GNU tar and Python write it by default."),
        ("item-after-the-end", good + end + good, None),
        ("header-cut-short", good[:511], None),
        ("content-missing", good[:512], None),
        ("content-cut-short", good[: 512 + 5], None),
        ("padding-cut-short", good[:-1], None),
        ("padding-not-zero", good[:-1] + b"\1" + end, None),
        ("size-too-large", one(_header(name, 8**11 - 1)), "The content ends before its size says."),
        ("old-type", one(_header(name, 8, (156, b"\0"))), "The type of a file before POSIX."),
        ("directory", one(_header(b"dir", 0, (156, b"5"))), None),
        ("symbolic-link", one(_header(b"link", 0, (156, b"2"), (157, b"/etc/passwd"))), None),
        ("hard-link", one(_header(b"link", 0, (156, b"1"), (157, b"one.json"))), None),
        ("pax-header", one(_header(b"pax", 8, (156, b"x"))), None),
        ("gnu-long-name", one(_header(b"././@LongLink", 8, (156, b"L"))), None),
        ("link-name", one(_header(name, 8, (157, b"x"))), None),
        ("mode", one(_header(name, 8, (100, b"0000644\0"))), None),
        ("user-number", one(_header(name, 8, (108, b"0001750\0"))), None),
        ("group-number", one(_header(name, 8, (116, b"0001750\0"))), None),
        ("time", one(_header(name, 8, (136, b"14543250200\0"))), None),
        ("user-name", one(_header(name, 8, (265, b"root"))), None),
        ("group-name", one(_header(name, 8, (297, b"root"))), None),
        ("device-numbers", one(_header(name, 8, (329, b"0000000\x000000000\0"))), "As some programs write them."),
        ("prefix", one(_header(name, 8, (345, b"dir"))), None),
        ("last-bytes", one(_header(name, 8, (511, b"\1"))), None),
        ("gnu-magic", one(_header(name, 8, (257, b"ustar  \0"))), None),
        ("no-magic", one(_header(name, 8, (257, bytes(8)))), None),
        ("size-ends-with-a-space", one(_header(name, 8, (124, b"00000000010 "))), None),
        ("size-with-spaces", one(_header(name, 8, (124, b"         10\0"))), None),
        ("size-with-a-sign", one(_header(name, 8, (124, b"+0000000010\0"))), None),
        ("size-of-twelve-digits", one(_header(name, 8, (124, b"000000000010"))), None),
        ("size-not-octal", one(_header(name, 8, (124, b"00000000008\0"))), None),
        ("size-in-binary", one(_header(name, 8, (124, b"\x80" + bytes(10) + b"\x08"))), "GNU's way to write a large size."),
        ("wrong-checksum", one(_header(name, 8, checksum=b"007777\0 ")), None),
        ("checksum-zero", one(_header(name, 8, checksum=b"0" * 8)), None),
        ("checksum-other-ending", one(_header(name, 8, checksum=b"%07o\0" % sum(_header(name, 8, checksum=b" " * 8)))),
         "The right sum in seven digits."),
        ("name-empty", one(_header(b"", 8)), None),
        ("name-upper-case", one(_header(b"One.json", 8)), None),
        ("name-absolute", one(_header(b"/one.json", 8)), None),
        ("name-parent", one(_header(b"a/../one.json", 8)), None),
        ("name-dot", one(_header(b"./one.json", 8)), None),
        ("name-hidden", one(_header(b"a/.one", 8)), None),
        ("name-option", one(_header(b"-one", 8)), None),
        ("name-empty-part", one(_header(b"a//one.json", 8)), None),
        ("name-ends-with-a-slash", one(_header(b"one/", 8)), None),
        ("name-backslash", one(_header(b"a\\one.json", 8)), None),
        ("name-space", one(_header(b"one json", 8)), None),
        ("name-newline", one(_header(b"one.json\n", 8)), None),
        ("name-not-ascii", one(_header("数据.json".encode(), 8)), None),
        ("name-bytes-after-the-end", one(_header(b"one.json\0two", 8)), None),
        ("second-item", good + one(_header(name, 8, (156, b"5"))), "The first one is fine."),
    ]:
        try:
            bref.read_tar(data)
        except bref.BackupError as e:
            refuse.append(_case(case_id, note, tar=pieces(data), error=str(e)))
        else:
            raise AssertionError(f"{case_id} is read")
    return vector_file(
        "backup/tar",
        SPEC,
        "The tar file inside a backup file, and of a face-to-face migration. write: the items and the one way to "
        "write them; reading gives the same items. refuse: what a reader must not take for one. Every case but the "
        "ones about the checksum has the right checksum. Bytes are lists of pieces: text (UTF-8, with \\u0000 for "
        "zero bytes), or hex repeated `times` times.",
        write=write,
        refuse=refuse,
    )


# ---------------------------------------------------------------------------
# backup/body.json


class _Identity:
    def __init__(self, label: str) -> None:
        self.seed = hashlib.sha256(f"usir test vector: {label}".encode()).digest()[: idref.SEED_BYTES]
        self.private = idref.identity_signing_seed(self.seed)
        self.public = idref.identity_public_key(self.seed)
        self.user_id = ref.user_id(ref.key_localpart(self.public), SERVER)


def _json(value: Any) -> bytes:
    return ref.canonical_json(value)


def _jsonl(*lines: Any) -> bytes:
    return b"".join(line if isinstance(line, bytes) else _json(line) + b"\n" for line in lines)


def _manifest(user_id: Any, **changes: Any) -> tuple[str, bytes]:
    return "manifest.json", _json({"v": 1, "user_id": user_id, "created_ts": T0, **changes})


ROOT, SECOND, OTHER = _Identity("backup root"), _Identity("backup second"), _Identity("backup other")
ROTATION = idref.rotation_statement(ROOT.private, SECOND.public, T0)
SECRETS = {
    "m.cross_signing.master": base64.b64encode(_test_bytes("backup master", 32)).decode().rstrip("="),
    "m.cross_signing.self_signing": base64.b64encode(_test_bytes("backup self-signing", 32)).decode().rstrip("="),
    "m.cross_signing.user_signing": base64.b64encode(_test_bytes("backup user-signing", 32)).decode().rstrip("="),
    "m.megolm_backup.v1": base64.b64encode(_test_bytes("backup key backup", 32)).decode().rstrip("="),
    "org.usir.record_key": sref.record_key_secret(
        _test_bytes("backup record key", 32), ref.public_key(_test_bytes("backup master", 32))
    ),
}
ROOM = "!pR7tY1uI3oP5aS7dF9gH1jK3lZ5xC7vB9nM1qW3eR5t"
ROOM_KEY = {
    "algorithm": "m.megolm.v1.aes-sha2",
    "forwarding_curve25519_key_chain": [],
    "room_id": ROOM,
    "sender_claimed_keys": {"ed25519": ref.b64url(OTHER.public)},
    "sender_key": ref.b64url(_test_bytes("backup sender key", 32)),
    "session_id": ref.b64url(_test_bytes("backup session", 32)),
    "session_key": ref.b64url(b"\1" + _test_bytes("backup session key", 164)),
}
CONVERSATION = {
    "conversation": {"id": "dm-1", "kind": "direct", "room_id": ROOM, "last_activity": T0, "data": {}}
}
SECOND_CONVERSATION = {
    "conversation": {"id": "channel-1", "kind": "channel", "room_id": None, "last_activity": T0 - DAY, "data": {}}
}


def _setting_line(size: int) -> bytes:
    """A line that is this long with its newline."""
    start, end = b'{"setting":{"key":"', b'","value":1}}\n'
    return start + b"k" * (size - len(start) - len(end)) + end


def _message(conversation: str, number: int, body: str) -> dict[str, Any]:
    return {
        "message": {
            "conversation": conversation,
            "id": f"m{number}",
            "sender": OTHER.user_id,
            "timestamp": T0 + number,
            "event_id": None,
            "content": {"msgtype": "m.text", "body": body},
        }
    }


SETTING = {"setting": {"key": "privacy.never_use_server", "value": True}}
RECORD = {"record": {"module": "dm", "key": "peer/dm-1", "value": "e30"}}
UNREAD = {"unread": {"conversation": "dm-1", "count": 2}}
IDENTITY = ("identity.json", _json({"seed": ref.b64url(ROOT.seed), "chain": []}))
SECRETS_ITEM = ("secrets.json", _json({"secrets": SECRETS, "key_backup_version": "3"}))
ROOM_KEYS = ("room-keys/000001.jsonl", _jsonl(ROOM_KEY))
ARCHIVE = (
    "archive/000001.jsonl",
    _jsonl(SETTING, RECORD, CONVERSATION, UNREAD, _message("dm-1", 1, "你好 👋"), _message("dm-1", 2, "hello")),
)


def _said(message: str, role: str, size: Any, **changes: Any) -> dict[str, Any]:
    """What a backup says about a file."""
    said = {"conversation": "dm-1", "message": message, "event_id": None, "role": role, "size": size}
    return {**said, "unproven": None, **changes}


def _file(number: int, said: Any, *content: bytes) -> Items:
    """The items of a file: its description, and one for each piece."""
    description = said if isinstance(said, bytes) else _json(said)
    names = [f"attachments/{number:09}/{piece:06}" for piece in range(1, len(content) + 1)]
    return [(f"attachments/{number:09}.json", description), *zip(names, content, strict=True)]


FILES = [
    *_file(1, _said("m1", "small", 9), b"thumbnail"),
    *_file(2, _said("m2", "voice", 5), b"voice"),
    *_file(3, _said("m1", "picture", 7), b"picture"),
]
COMPLETE: Items = [_manifest(ROOT.user_id), IDENTITY, SECRETS_ITEM, ROOM_KEYS, ARCHIVE, *FILES]
KEY_FILE: Items = [
    _manifest(ROOT.user_id),
    ("identity.json", _json({"seed": ref.b64url(SECOND.seed), "chain": [ROTATION]})),
]


def _outcome(items: Items) -> dict[str, Any]:
    try:
        return {"result": "valid", **bref.read_items(items)}
    except bref.BackupError as e:
        return {"result": str(e)}


def backup_body() -> dict[str, Any]:
    manifest = _manifest(ROOT.user_id)
    root_seed, second_seed = ref.b64url(ROOT.seed), ref.b64url(SECOND.seed)

    def identity(value: Any) -> Items:
        content = value if isinstance(value, bytes) else _json(value)
        return [manifest, ("identity.json", content), SECRETS_ITEM]

    def secrets(value: Any) -> Items:
        return [manifest, IDENTITY, ("secrets.json", value if isinstance(value, bytes) else _json(value)), ARCHIVE]

    def archive(*lines: Any) -> Items:
        return [manifest, ("archive/000001.jsonl", _jsonl(*lines))]

    mib = bref.PIECE_BYTES
    one_mib = b"\1" * mib

    def picture(size: Any, **changes: Any) -> dict[str, Any]:
        return {**_said("m1", "picture", size), **changes}

    def without(field: str) -> dict[str, Any]:
        return {name: value for name, value in picture(3).items() if name != field}

    def files(said: Any, *content: bytes) -> Items:
        """A backup with this file as the first one."""
        return [manifest, ARCHIVE, *_file(1, said, *content)]

    def nested(depth: int) -> dict[str, Any]:
        """A message whose line is nested to this depth: three objects, then arrays."""
        line, inner = _message("dm-1", 1, "deep"), 0
        for _ in range(depth - 3):
            inner = [inner]
        line["message"]["content"]["x"] = inner
        return line

    changed_sig = {**ROTATION, "sig": ("B" if ROTATION["sig"][0] == "A" else "A") + ROTATION["sig"][1:]}
    declaration = {"v": 2, "note": "any object"}
    cases = []
    for case_id, items, note in [
        ("complete", COMPLETE, None),
        ("manifest-only", [_manifest(REGULAR)], "An account with nothing on the phone yet."),
        ("regular-account", [_manifest(REGULAR), SECRETS_ITEM, ROOM_KEYS, ARCHIVE], "It has no identity.json."),
        # The names and their order.
        ("nothing", [], None),
        ("no-manifest", [IDENTITY, SECRETS_ITEM], None),
        ("manifest-second", [IDENTITY, manifest], None),
        ("unknown-item-first", [("a-later-item", b""), manifest], None),
        ("manifest-twice", [manifest, manifest], None),
        ("identity-twice", [manifest, IDENTITY, IDENTITY], None),
        ("secrets-before-identity", [manifest, SECRETS_ITEM, IDENTITY], None),
        ("archive-before-room-keys", [manifest, ARCHIVE, ROOM_KEYS], None),
        ("two-archive-items", [manifest, ARCHIVE, ("archive/000002.jsonl", _jsonl(_message("dm-1", 3, "3")))],
         "The conversation of the first item goes on in the second."),
        ("archive-starts-at-0", [manifest, ("archive/000000.jsonl", ARCHIVE[1])], None),
        ("archive-starts-at-2", [manifest, ("archive/000002.jsonl", ARCHIVE[1])], None),
        ("archive-number-missing", [manifest, ARCHIVE, ("archive/000003.jsonl", _jsonl(SETTING))], None),
        ("archive-number-twice", [manifest, ARCHIVE, ARCHIVE], None),
        ("unknown-items", [manifest, ("communities.json", b"\xff"), ARCHIVE, ("stickers/1", b"\0\1"), ("archive/1.jsonl", b"x"), ("archive", b"")],
         "Skipped, whatever they hold, and named to the user."),
        # The manifest.
        ("version-2", [("manifest.json", _json({"v": 2, "accounts": []})), ("identity.json", b"?")],
         "A later version, whatever it holds."),
        ("version-0", [_manifest(REGULAR, v=0)], None),
        ("version-true", [_manifest(REGULAR, v=True)], None),
        ("version-text", [_manifest(REGULAR, v="1")], None),
        ("version-missing", [("manifest.json", _json({"user_id": REGULAR, "created_ts": T0}))], None),
        ("version-out-of-range", [("manifest.json", b'{"v":9007199254740992}')], "Outside the limits of canonical JSON: no later version."),
        ("manifest-more-fields", [_manifest(REGULAR, app="1.2.3")], None),
        ("manifest-not-canonical", [("manifest.json", b'{ "v": 1, "user_id": "%s",\n "created_ts": 0 }' % REGULAR.encode())], None),
        ("manifest-duplicate-key", [("manifest.json", b'{"user_id":"%s",' % REGULAR.encode() + _manifest(ROOT.user_id)[1][1:])], None),
        ("manifest-empty", [("manifest.json", b"")], None),
        ("manifest-array", [("manifest.json", b"[1]")], None),
        ("manifest-not-utf-8", [("manifest.json", b'{"v":1,"x":"\xff"}')], None),
        ("user-id-missing", [("manifest.json", _json({"v": 1, "created_ts": T0}))], None),
        ("user-id-number", [_manifest(5)], None),
        ("user-id-of-no-account", [_manifest("@alice:hs1.usir.test")], None),
        ("user-id-without-server", [_manifest("@uaaaaaaaaaaaaaaaa")], None),
        ("created-negative", [_manifest(REGULAR, created_ts=-1)], None),
        ("created-on-the-last-date", [_manifest(REGULAR, created_ts=8_640_000_000_000_000)], None),
        ("created-after-the-last-date", [_manifest(REGULAR, created_ts=8_640_000_000_000_001)], "Nobody can show it."),
        ("created-text", [_manifest(REGULAR, created_ts=str(T0))], None),
        ("created-float", [("manifest.json", _manifest(REGULAR)[1].replace(str(T0).encode(), b"1.5"))], None),
        # The seed and the chain.
        ("rotated-identity", identity({"seed": second_seed, "chain": [ROTATION], "declaration": declaration}), None),
        ("chain-missing-a-step", identity({"seed": second_seed, "chain": []}),
         "The seed is not the root key's: the secrets are not used either."),
        ("chain-ends-elsewhere", identity({"seed": ref.b64url(OTHER.seed), "chain": [ROTATION]}), None),
        ("chain-with-the-root-seed", identity({"seed": root_seed, "chain": [ROTATION]}), "The seed from before the rotation."),
        ("chain-changed-signature", identity({"seed": second_seed, "chain": [changed_sig]}), None),
        ("chain-of-another-identity", [_manifest(OTHER.user_id), ("identity.json", _json({"seed": second_seed, "chain": [ROTATION]}))], None),
        ("chain-65", identity({"seed": second_seed, "chain": [1] * 65}), None),
        ("identity-of-a-regular-account", [_manifest(REGULAR), IDENTITY], None),
        ("chain-not-an-array", identity({"seed": root_seed, "chain": {}}), "Only this item is lost."),
        ("chain-missing", identity({"seed": root_seed}), None),
        ("seed-short", identity({"seed": ref.b64url(ROOT.seed[:15]), "chain": []}), None),
        ("seed-padded", identity({"seed": root_seed + "==", "chain": []}), None),
        ("seed-missing", identity({"chain": []}), None),
        ("seed-number", identity({"seed": 1, "chain": []}), None),
        ("identity-not-json", identity(b"seed"), None),
        ("declaration-not-an-object", identity({"seed": root_seed, "chain": [], "declaration": "x"}), "Not used, and nothing else is lost."),
        ("identity-more-fields", identity({"seed": root_seed, "chain": [], "ext": 1}), None),
        ("secrets-without-a-seed", [manifest, SECRETS_ITEM], "A key identity: nobody can tell who wrote them."),
        ("empty-secrets-with-a-bad-seed", [manifest, ("identity.json", b"seed"), ("secrets.json", _json({"secrets": {}}))], None),
        # The secrets.
        ("some-secrets", secrets({"secrets": {"org.usir.record_key": SECRETS["org.usir.record_key"]}}), None),
        ("no-secrets", secrets({"secrets": {}}), None),
        ("unknown-secret", secrets({"secrets": {**SECRETS, "org.usir.later": "x"}, "key_backup_version": "3"}), None),
        ("secret-not-a-string", secrets({"secrets": {**SECRETS, "m.megolm_backup.v1": 1}, "key_backup_version": "3"}), "Only this item is lost."),
        ("secrets-missing", secrets({"key_backup_version": "3"}), None),
        ("secrets-array", secrets({"secrets": []}), None),
        ("key-backup-version-number", secrets({"secrets": SECRETS, "key_backup_version": 3}), None),
        ("key-backup-version-empty", secrets({"secrets": SECRETS, "key_backup_version": ""}), None),
        ("secrets-not-json", secrets(b"{"), None),
        # The size of an item.
        ("item-of-8-mib", archive(_setting_line(bref.MAX_ITEM_BYTES)), "The most a known item holds."),
        ("item-over-8-mib", archive(_setting_line(bref.MAX_ITEM_BYTES + 1)), None),
        ("unknown-item-over-8-mib", [manifest, ("stickers/1", bytes(bref.MAX_ITEM_BYTES + 1))], "Skipped like any other."),
        # Lines.
        ("room-key-lines", [manifest, ("room-keys/000001.jsonl", _jsonl(ROOM_KEY, b"[]\n", b"{\n", b"\n", ROOM_KEY))], "Three lines are lost."),
        ("no-lines", [manifest, ("room-keys/000001.jsonl", b""), ("archive/000001.jsonl", b"")], None),
        ("last-line-without-a-newline", archive(SETTING, _json(RECORD)), "Read all the same."),
        ("line-not-utf-8", archive(SETTING, b'{"setting":{"key":"\xff","value":1}}\n', RECORD), None),
        ("line-127-deep", archive(CONVERSATION, nested(127)), "The deepest line that is read."),
        ("line-128-deep", archive(CONVERSATION, nested(128), UNREAD),
         "The sender of a message decides how deep it is. Only this line is lost."),
        ("line-with-two-keys", archive({**SETTING, **RECORD}, RECORD), None),
        ("line-without-a-key", archive({}, RECORD), None),
        ("unknown-kinds", archive({"poll": {"id": "p1"}}, SETTING, {"sticker": 5}, {"poll": {}}), "Skipped, and named to the user."),
        ("value-not-an-object", archive({"setting": 1}, {"record": []}, {"conversation": "dm-1"}, SETTING), None),
        ("two-conversations", archive(CONVERSATION, _message("dm-1", 1, "a"), SECOND_CONVERSATION, _message("channel-1", 2, "b")), None),
        ("message-before-its-conversation", archive(_message("dm-1", 1, "a"), CONVERSATION, _message("dm-1", 2, "b")), None),
        ("message-of-an-earlier-conversation", archive(CONVERSATION, SECOND_CONVERSATION, _message("dm-1", 1, "a"), UNREAD), None),
        ("message-without-a-conversation", archive(CONVERSATION, {"message": {"id": "m1"}}, {"unread": {"count": 1}}), None),
        ("conversation-without-an-id", archive({"conversation": {"kind": "direct"}}, _message("dm-1", 1, "a"), SETTING), None),
        ("settings-anywhere", archive(CONVERSATION, SETTING, _message("dm-1", 1, "a"), RECORD), "Only messages and unread counts depend on their place."),
        # Pictures, voice messages and files.
        ("file-of-one-mib", files(picture(mib), one_mib), "One full piece."),
        ("file-of-more-pieces", files(picture(2 * mib + 3), one_mib, b"\2" * mib, b"end"), None),
        ("file-without-a-byte", [*files(picture(0)), *_file(2, _said("m2", "document", 1), b"b")], None),
        ("file-of-a-channel", files(_said("m9", "document", 3, conversation="channel-1", event_id="$event"), b"abc"), None),
        ("files-without-an-archive", [manifest, *_file(1, picture(3), b"abc")], "Whether there is a message for them, the archive on the phone says."),
        ("file-more-fields", files({**picture(3), "name": "a.jpg"}, b"abc"), None),
        ("file-not-canonical", files(b'{ "size": 3, "role": "picture",\n "message": "m1", "event_id": null, "conversation": "dm-1" }', b"abc"), None),
        ("file-without-an-event", files(without("event_id"), b"abc"), "The same as null."),
        ("file-without-a-doubt", files(without("unproven"), b"abc"), "The same as null."),
        ("file-in-doubt", files(picture(3, unproven="doubt"), b"abc"), "It is not certain who wrote the message."),
        ("file-from-an-old-backup", files(picture(3, unproven="old_backup"), b"abc"), "Whoever had the old key may have made it up."),
        ("file-in-a-doubt-of-later", files(picture(3, unproven="handed over"), b"abc"), "What this version does not know is trusted least."),
        ("file-doubt-not-text", files(picture(3, unproven=True), b"abc"), None),
        ("file-role-of-later", [*files(_said("m1", "sticker", "?"), b"abc"), *_file(2, picture(1), b"b")], "Skipped with its pieces, and named to the user."),
        ("file-not-json", [*files(b"{", b"abc"), *_file(2, picture(1), b"b")], "Only this file is lost."),
        ("file-not-an-object", files(b"[1]", b"abc"), None),
        ("file-without-a-conversation", files(without("conversation"), b"abc"), None),
        ("file-without-a-message", files(without("message"), b"abc"), None),
        ("file-without-a-role", files(without("role"), b"abc"), None),
        ("file-without-a-size", files(without("size"), b"abc"), None),
        ("file-message-number", files(picture(3, message=1), b"abc"), None),
        ("file-event-number", files(picture(3, event_id=1), b"abc"), None),
        ("file-size-text", files(picture("3"), b"abc"), None),
        ("file-size-float", files(_json(picture(3)).replace(b'"size":3', b'"size":3.0'), b"abc"), None),
        ("file-size-negative", files(picture(-1)), None),
        ("file-size-largest", files(picture(2**53 - 1), one_mib), "It is missing most of its bytes."),
        ("file-size-too-large", files(_json(picture(1)).replace(b'"size":1', b'"size":9007199254740992'), b"a"), None),
        ("file-cut-short", [*files(picture(mib + 3), one_mib), *_file(2, picture(1), b"b")], "The phone that wrote it could not read the rest. Only this file is lost."),
        ("file-cut-short-at-the-end", files(picture(mib + 3), one_mib), None),
        ("file-without-its-pieces", files(picture(3)), None),
        ("piece-too-short", files(picture(5), b"abc", b"de"), "All of its bytes, and cut in the wrong place."),
        ("piece-too-long", files(picture(3), b"abcd"), None),
        ("piece-over-one-mib", files(picture(mib + 1), one_mib + b"\1"), None),
        ("piece-over-8-mib", files(picture(8 * mib + 1), bytes(8 * mib + 1)), None),
        ("piece-too-many", [*files(picture(3), b"abc", b"d", b"e"), *_file(2, picture(1), b"b")], "The file is good, and what comes after it is lost."),
        ("piece-after-a-file-without-a-byte", files(picture(0), b""), None),
        ("file-starts-at-0", [manifest, ARCHIVE, *_file(0, picture(3), b"abc")], None),
        ("file-starts-at-2", [manifest, ARCHIVE, *_file(2, picture(3), b"abc")], None),
        ("file-number-twice", [*files(picture(3), b"abc"), *_file(1, picture(3), b"abc")], None),
        ("file-number-missing", [*files(picture(3), b"abc"), *_file(3, picture(3), b"abc")], None),
        ("file-number-missing-after-one-left-out", [*files(b"{", b"abc"), *_file(3, picture(3), b"abc")], None),
        ("piece-first", [manifest, ARCHIVE, ("attachments/000000001/000001", b"abc")], None),
        ("piece-of-another-file", [*files(picture(3)), ("attachments/000000002/000001", b"abc")], None),
        ("piece-of-the-file-before", [*files(picture(3)), *_file(2, picture(3)), ("attachments/000000001/000001", b"abc")], None),
        ("piece-0", [*files(picture(3)), ("attachments/000000001/000000", b"abc")], None),
        ("piece-starts-at-2", [*files(picture(3)), ("attachments/000000001/000002", b"abc")], None),
        ("piece-twice", [*files(picture(mib + 3), one_mib), ("attachments/000000001/000001", one_mib)], None),
        ("piece-number-missing-in-one-left-out", [*files(b"{", b"abc"), ("attachments/000000001/000003", b"d")], None),
        ("archive-after-the-files", [manifest, *_file(1, picture(3), b"abc"), ARCHIVE], None),
        ("unknown-items-between-pieces", [*files(picture(mib + 3), one_mib), ("stickers/1", b"x"), ("attachments/000000001/000002", b"abc")], None),
        ("unknown-names-of-files", [manifest, *((name, b"x") for name in [
            "attachments/1.json", "attachments/000000001", "attachments/000000001.jsonl", "attachments/0000000001.json",
            "attachments/000000001/1", "attachments/000000001/000001.json", "attachments/000000001.json/000001", "attachments",
        ])], "Not the names of this version."),
    ]:
        cases.append(
            _case(
                case_id,
                note,
                items=[{"name": name, "content": pieces(content)} for name, content in items],
                **_outcome(items),
            )
        )
    return vector_file(
        "backup/body",
        SPEC,
        "The items of a backup file and what a reader takes from them. result: valid, or the reason code that stops "
        "it. identity: the result of checking the seed and the chain, null without the item. secrets: the known "
        "secrets by name, null when the item is not used. room_keys and archive: the lines that can be used, the "
        "archive's by kind. files: the pictures, voice messages and files that are whole, with the SHA-256 of their "
        "bytes. unknown: what a later version wrote, to tell the user about; files has the roles. unreadable: the "
        "lines and the files that are lost. Contents are lists of pieces, see tar.json.",
        cases=cases,
    )


# ---------------------------------------------------------------------------
# backup/file.json


def _expand(file: list[dict[str, Any]], base: bytes = b"") -> bytes:
    """The bytes that a list of pieces stands for."""
    out = b""
    for piece in file:
        if "base" in piece:
            start, end = piece["base"]
            assert 0 <= start < end <= len(base)
            out += base[start:end]
        elif "text" in piece:
            out += piece["text"].encode("utf-8")
        else:
            out += bytes.fromhex(piece["hex"]) * piece.get("times", 1)
    return out


def backup_file() -> dict[str, Any]:
    chunk, sealed_chunk, head = bref.CHUNK_BYTES, bref.CHUNK_BYTES + bref.TAG_BYTES, bref.HEADER_BYTES
    pattern = _test_bytes("backup body", 61)  # does not divide a chunk, so no two chunks are the same

    def body_of(size: int) -> list[dict[str, Any]]:
        whole, rest = divmod(size, len(pattern))
        parts: list[dict[str, Any]] = [{"hex": pattern.hex(), "times": whole}] if whole else []
        return parts + ([{"hex": pattern[:rest].hex()}] if rest else [])

    def salt_of(case_id: str) -> bytes:
        return _test_bytes(f"backup file salt {case_id}", bref.SALT_BYTES)

    files: dict[str, bytes] = {}
    seal = []
    for case_id, size, note in [
        ("one-byte", 1, None),
        ("one-chunk", chunk, "The last chunk may be a full one."),
        ("one-byte-more", chunk + 1, None),
        ("three-chunks", 2 * chunk + 1000, None),
    ]:
        data = bref.seal_file(PASSWORD, salt_of(case_id), LEAST["m_kib"], LEAST["t"], _expand(body_of(size)))
        files[case_id] = data
        ends = [*range(head + sealed_chunk, len(data), sealed_chunk), len(data)]
        seal.append(
            _case(
                case_id,
                note,
                password=PASSWORD,
                salt_hex=salt_of(case_id).hex(),
                **LEAST,
                body=body_of(size),
                body_size=size,
                header_hex=data[:head].hex(),
                tags_hex=[data[at - bref.TAG_BYTES : at].hex() for at in ends],
                file_size=len(data),
                file_sha256=hashlib.sha256(data).hexdigest(),
            )
        )

    small, big = files["one-byte"], files["three-chunks"]

    def part(start: int, end: int) -> dict[str, Any]:
        return {"base": [start, end]}

    def flipped(data: bytes, at: int) -> list[dict[str, Any]]:
        rest = [part(at + 1, len(data))] if at + 1 < len(data) else []
        return [part(0, at), {"hex": bytes([data[at] ^ 1]).hex()}, *rest]

    def params(memory_kib: int, passes: int) -> list[dict[str, Any]]:
        written = memory_kib.to_bytes(4, "big") + passes.to_bytes(4, "big")
        return [part(0, 15), {"hex": written.hex()}, part(23, len(small))]

    def chunk_of(case_id: str, index: int, last: bool, plaintext: bytes) -> dict[str, Any]:
        """A chunk under the key of a file, as its writer must not write it."""
        key = bref.body_key(bref.argon2id(PASSWORD, salt_of(case_id), LEAST["m_kib"], LEAST["t"]))
        return {"hex": bref.seal_chunk(key, index, last, plaintext).hex()}

    header, all_small = part(0, head), part(0, len(small))
    first, second = part(head, head + sealed_chunk), part(head + sealed_chunk, head + 2 * sealed_chunk)
    third = part(head + 2 * sealed_chunk, len(big))

    def after_mark(mark: str) -> list[dict[str, Any]]:
        return [{"text": mark}, part(len(bref.MAGIC), len(small))]

    open_cases = []
    for case_id, base, password, file, note in [
        ("empty-file", "one-byte", PASSWORD, [], None),
        ("another-file", "one-byte", PASSWORD, [{"text": "PK\u0003\u0004 not a backup"}], None),
        ("mark-cut-short", "one-byte", PASSWORD, [part(0, 12)], None),
        ("mark-in-upper-case", "one-byte", PASSWORD, after_mark("USIR-BACKUP-V1\n"), None),
        ("mark-without-a-version", "one-byte", PASSWORD, [part(0, 13)], None),
        ("mark-without-a-newline", "one-byte", PASSWORD, [part(0, 14)], None),
        ("mark-with-cr-lf", "one-byte", PASSWORD, after_mark("usir-backup-v1\r\n"),
         "Changed on its way by a program that took it for text."),
        ("version-2", "one-byte", PASSWORD, after_mark("usir-backup-v2\n"), None),
        ("version-10", "one-byte", PASSWORD, after_mark("usir-backup-v10\n"), None),
        ("header-cut-short", "one-byte", PASSWORD, [part(0, head - 1)], None),
        ("memory-too-small", "one-byte", PASSWORD, params(bref.MIN_MEMORY_KIB - 1, 2), None),
        ("memory-too-large", "one-byte", PASSWORD, params(bref.MAX_MEMORY_KIB + 1, 2), None),
        ("memory-of-32-bits", "one-byte", PASSWORD, params(2**32 - 1, 2), None),
        ("no-pass", "one-byte", PASSWORD, params(bref.MIN_MEMORY_KIB, 0), None),
        ("one-pass", "one-byte", PASSWORD, params(bref.MIN_MEMORY_KIB, 1), None),
        ("too-much-work", "one-byte", PASSWORD, params(bref.MAX_MEMORY_KIB, 5), "The memory is in its range, the product is not."),
        ("too-many-passes", "one-byte", PASSWORD, params(bref.MIN_MEMORY_KIB, bref.MAX_WORK // bref.MIN_MEMORY_KIB + 1), None),
        ("work-over-32-bits", "one-byte", PASSWORD, params(65536, 65537), "In 32 bits the product would be 65536."),
        ("changed-passes", "one-byte", PASSWORD, params(bref.MIN_MEMORY_KIB, 3), "In range, so it looks like another password."),
        ("changed-memory", "one-byte", PASSWORD, params(bref.MIN_MEMORY_KIB + 1, 2), None),
        ("changed-salt", "one-byte", PASSWORD, flipped(small, 23), None),
        ("changed-check-value", "one-byte", PASSWORD, flipped(small, 39), None),
        ("changed-last-byte-of-the-check-value", "one-byte", PASSWORD, flipped(small, head - 1), None),
        ("another-password", "one-byte", PASSWORD[:-1], [all_small], None),
        ("password-in-upper-case", "one-byte", PASSWORD.upper(), [all_small], None),
        ("empty-password", "one-byte", "", [all_small], None),
        ("header-only", "one-byte", PASSWORD, [header], None),
        ("shorter-than-a-tag", "one-byte", PASSWORD, [part(0, head + 15)], None),
        ("tag-cut-short", "one-byte", PASSWORD, [part(0, len(small) - 1)], None),
        ("changed-content", "one-byte", PASSWORD, flipped(small, head), None),
        ("changed-tag", "one-byte", PASSWORD, flipped(small, len(small) - 1), None),
        ("byte-after-the-end", "one-byte", PASSWORD, [all_small, {"hex": "00"}], None),
        ("only-chunk-empty", "one-byte", PASSWORD, [header, chunk_of("one-byte", 0, True, b"")],
         "It passes the authentication. A writer never writes it."),
        ("only-chunk-not-marked-last", "one-byte", PASSWORD, [header, chunk_of("one-byte", 0, False, b"a")], None),
        ("last-chunk-empty", "three-chunks", PASSWORD, [header, first, chunk_of("three-chunks", 1, True, b"")],
         "It passes the authentication. The chunk before it should have been the last one."),
        ("changed-second-chunk", "three-chunks", PASSWORD, flipped(big, head + sealed_chunk + 5), None),
        ("cut-after-the-first-chunk", "three-chunks", PASSWORD, [header, first], None),
        ("cut-after-the-second-chunk", "three-chunks", PASSWORD, [header, first, second], None),
        ("cut-in-the-last-chunk", "three-chunks", PASSWORD, [part(0, len(big) - 100)], None),
        ("one-byte-of-the-last-chunk", "three-chunks", PASSWORD, [part(0, head + 2 * sealed_chunk + 1)], None),
        ("first-chunk-missing", "three-chunks", PASSWORD, [header, second, third], None),
        ("second-chunk-missing", "three-chunks", PASSWORD, [header, first, third], None),
        ("chunks-swapped", "three-chunks", PASSWORD, [header, second, first, third], None),
        ("chunk-twice", "three-chunks", PASSWORD, [header, first, first, second, third], None),
        ("last-chunk-twice", "three-chunks", PASSWORD, [part(0, len(big)), third], None),
        ("header-of-another-file", "three-chunks", PASSWORD, [{"hex": small[:head].hex()}, first, second, third], None),
        ("full-chunk-was-not-the-last", "one-byte-more", PASSWORD, [part(0, head + sealed_chunk)], None),
        ("full-last-chunk-then-a-byte", "one-chunk", PASSWORD, [part(0, head + sealed_chunk), {"hex": "00"}], None),
    ]:
        try:
            bref.open_file(password, _expand(file, files[base]))
        except bref.BackupError as e:
            open_cases.append(_case(case_id, note, base=base, password=password, file=file, error=str(e)))
        else:
            raise AssertionError(f"{case_id} opens")

    samples = []
    for case_id, salt, items, note in [
        ("complete", "sample", COMPLETE, "Every item of this version: the case complete of body.json."),
        ("key-file", "key file", KEY_FILE, "A key file: nothing but the identity, here one that rotated its key once."),
    ]:
        body = bref.write_tar(items)
        data = bref.seal_file(PASSWORD, salt_of(salt), LEAST["m_kib"], LEAST["t"], body)
        samples.append(
            _case(
                case_id,
                note,
                password=PASSWORD,
                file_base64=base64.b64encode(data).decode(),
                body_sha256=hashlib.sha256(body).hexdigest(),
                **_outcome(items),
            )
        )
    return vector_file(
        "backup/file",
        SPEC,
        "Whole backup files. seal: the file that a password, a salt, the parameters and a body give, as its header, "
        "the tag of every chunk, its size and its SHA-256; opening it gives the body back. The bodies are just bytes, "
        "no tar files. open: files that do not open, with the reason code; they are made from a file of seal (base) "
        'and ranges of it ({"base": [from, to]}, without the byte at `to`). samples: a complete file and a key '
        "file in standard base64, the SHA-256 of their bodies, and what a reader takes from them as in body.json.",
        seal=seal,
        open=open_cases,
        samples=samples,
    )


GENERATORS = {
    "backup/password.json": backup_password,
    "backup/tar.json": backup_tar,
    "backup/body.json": backup_body,
    "backup/file.json": backup_file,
}
