# SPDX-License-Identifier: AGPL-3.0-only
"""Independent checks of WP10's test vectors (contracts/testvectors/report/).

tools/testvectors/wp10/megolm_ref.py produces these vectors with `cryptography`. The
tests here work them out another way: the ratchet step by step as the Megolm
specification defines it, and against values of vodozemac, the implementation in the
app; HKDF (RFC 5869) from the standard library, the fields of a message with Google's
protobuf library, signatures with libsodium (PyNaCl) and CBC by hand. `check` is a
second reading of what MegolmEvidence in contracts/http/client-governance.yaml says the
server checks, and `files_of` one of where a message names files.
"""

import base64
import hashlib
import hmac
import itertools
import json
import math
import re
import sys
from collections.abc import Iterator
from pathlib import Path

import pytest
import yaml
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from google.protobuf import descriptor_pb2, descriptor_pool, message_factory
from google.protobuf.message import DecodeError
from google.protobuf.unknown_fields import UnknownFieldSet
from nacl.exceptions import BadSignatureError
from nacl.signing import SigningKey, VerifyKey

ROOT = Path(__file__).resolve().parents[2]
VECTORS = ROOT / "contracts" / "testvectors"
sys.path.insert(0, str(ROOT / "tools" / "testvectors"))

from wp10 import megolm_ref as ref  # noqa: E402

CHECKED_FILES = ["report/megolm-evidence.json", "report/attachments.json"]

DATA = json.loads((VECTORS / CHECKED_FILES[0]).read_text(encoding="utf-8"))
SESSION = DATA["session"]
SCHEMAS = "contracts/http/{}.yaml"

# The start of the SHA-256 of the ratchet at each index, from vodozemac 0.10.0 (Python
# bindings), which is not needed to run the tests:
#
#   session = InboundGroupSession.import_session(ExportedSessionKey(session_export))
#   sha256(base64decode(session.export_at(index).to_base64())[5:133])
VODOZEMAC = {
    1: "ed69b2b2587e57765c2ed3833915bc8d",
    2: "4e1378e4ed4924c9cfb934f7eaf5b56c",
    3: "ade74e97040433cee3e578da34496543",
    254: "444e4f658178a741d5efa542140794b2",
    255: "d32871c73ab36f91d0a774c1278954c3",
    256: "e4b6ce91102e15ac6956902cf9dd8304",
    257: "e4fa486dac3a5e28074b82d712a08c71",
    511: "2b7b1f30cf89b4a54a3d1b22f0f504b7",
    512: "554e74b320a43dcb7d50a59be50bf213",
    4660: "ed65bd0c4eeb3afa03be98ba7066c4ff",
    65535: "79b15f927cc10c2f231f17cc4263967e",
    65536: "ab7d69b2ab85ce7a71bb75f6b252dcf0",
    65537: "80cc3b9b25c1ecf60cc8d9e129518b5d",
    65792: "aa4a054daaa0254153b7b687911e1de0",
    16777215: "67c0655e4e8522efc44db4f281be1e98",
    16777216: "274d44c080394dc784dddd1ea608d264",
    16777217: "33bdd25136bfa3bace013c0d16381ac4",
    16843009: "5a9c13d4897b4dd2739524ad0d1a9b6e",
    16909060: "74a6ead6d987dace0d7c9e1e7d0e3e34",
    2147483647: "b28bc73176aecdadfb021ec547d6bb17",
    4294967040: "91bab7812735e16cabe5a1d686b0a949",
    4294967294: "25f3e3ca93b48917a6dcd5ca8f6694d2",
    4294967295: "8ed194786d651e7e3565e3ad67a98086",
}


def _b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii").rstrip("=")


def _unb64(text: str) -> bytes:
    data = base64.b64decode(text + "=" * (-len(text) % 4), validate=True)
    if _b64(data) != text.rstrip("="):
        raise ValueError("unused bits are set")
    return data


def _unb64url(text: str) -> bytes:
    return base64.b64decode(text + "=" * (-len(text) % 4), altchars=b"-_", validate=True)


def _hmac(key: bytes, data: bytes) -> bytes:
    return hmac.new(key, data, hashlib.sha256).digest()


def _schema(file: str, name: str) -> dict:
    text = (ROOT / SCHEMAS.format(file)).read_text(encoding="utf-8")
    return yaml.safe_load(text)["components"]["schemas"][name]


# ---------------------------------------------------------------------------
# The ratchet


def _start() -> bytes:
    """R_0, from the export at index 0."""
    export = _unb64(SESSION["session_export"])
    assert len(export) == 165
    assert export[:5] == bytes([1, 0, 0, 0, 0])  # the version and the index
    assert export[133:] == _unb64(SESSION["session_id"])
    return export[5:133]


def _step(r: tuple[bytes, ...], i: int) -> tuple[bytes, ...]:
    """R_i from R_(i-1), exactly as the specification defines it."""
    if i % 2**24 == 0:
        return tuple(_hmac(r[0], bytes([k])) for k in (0, 1, 2, 3))
    if i % 2**16 == 0:
        return (r[0], *(_hmac(r[1], bytes([k])) for k in (1, 2, 3)))
    if i % 2**8 == 0:
        return (r[0], r[1], *(_hmac(r[2], bytes([k])) for k in (2, 3)))
    return (r[0], r[1], r[2], _hmac(r[3], b"\x03"))


def test_the_ratchet_step_by_step() -> None:
    start = _start()
    wanted = {i for i in VODOZEMAC if i < 70000} | {m["index"] for m in DATA["messages"] if m["index"] < 70000}
    listed = {m["index"]: m["ratchet_hex"] for m in DATA["messages"]}
    r = tuple(start[i : i + 32] for i in range(0, 128, 32))
    assert listed[0] == start.hex()
    for i in range(1, max(wanted) + 1):
        r = _step(r, i)
        if i in wanted:
            assert ref.ratchet_at(start, i) == b"".join(r), i
            assert i not in listed or listed[i] == b"".join(r).hex(), i


def test_the_ratchet_agrees_with_vodozemac() -> None:
    start = _start()
    for index, digest in VODOZEMAC.items():
        assert hashlib.sha256(ref.ratchet_at(start, index)).hexdigest()[:32] == digest, index
    for m in DATA["messages"]:
        ratchet = bytes.fromhex(m["ratchet_hex"])
        if m["index"] > 0:
            assert hashlib.sha256(ratchet).hexdigest()[:32] == VODOZEMAC[m["index"]], m["id"]


# ---------------------------------------------------------------------------
# The messages


def _expand(key: bytes) -> bytes:
    """RFC 5869, section 2.3: 80 bytes with the info MEGOLM_KEYS."""
    first = _hmac(key, b"MEGOLM_KEYS\x01")
    second = _hmac(key, first + b"MEGOLM_KEYS\x02")
    third = _hmac(key, second + b"MEGOLM_KEYS\x03")
    return (first + second + third)[:80]


class Refused(Exception):
    """A check that fails; its text is the failure of EvidenceResult."""


def _fields_class() -> type:
    """The fields of a Megolm message. In proto2, so that an index of 0 is written."""
    field = descriptor_pb2.FieldDescriptorProto
    file = descriptor_pb2.FileDescriptorProto(name="megolm.proto", syntax="proto2")
    message = file.message_type.add(name="Fields")
    for number, name, kind in ((1, "index", field.TYPE_UINT32), (2, "ciphertext", field.TYPE_BYTES)):
        message.field.add(name=name, number=number, type=kind, label=field.LABEL_OPTIONAL)
    pool = descriptor_pool.DescriptorPool()
    pool.Add(file)
    return message_factory.GetMessageClass(pool.FindMessageTypeByName("Fields"))


Fields = _fields_class()


def _read_message(message: bytes) -> tuple[int, bytes, bytes]:
    """The index, the ciphertext, and what the MAC covers: the version and both fields as
    Megolm writes them, whichever way they arrived."""
    if message[0] != 3:
        raise Refused("message_version")
    try:
        fields = Fields.FromString(message[1:-72])
    except DecodeError:
        raise Refused("message_malformed") from None
    if any(unknown.field_number in (1, 2) for unknown in UnknownFieldSet(fields)):
        raise Refused("message_malformed")  # one of the two, but of another type
    usual = Fields(index=fields.index, ciphertext=fields.ciphertext)
    return fields.index, fields.ciphertext, message[:1] + usual.SerializeToString()


def _open(key: bytes, public_key: bytes, message: bytes) -> tuple[int, bytes]:
    """The index and plaintext of a Megolm message, once its signature and MAC hold."""
    index, ciphertext, body = _read_message(message)
    mac, signature = message[-72:-64], message[-64:]
    try:
        VerifyKey(public_key).verify(body + mac, signature)
    except BadSignatureError:
        raise Refused("bad_signature") from None
    keys = _expand(key)
    if _hmac(keys[32:64], body)[:8] != mac:
        raise Refused("bad_mac")
    if len(ciphertext) % 16 != 0:
        raise Refused("bad_ciphertext")
    # CBC by hand: each block of the ciphertext covers the next one of the plaintext.
    ecb = Cipher(algorithms.AES(keys[:32]), modes.ECB()).decryptor()  # noqa: S305
    decrypted = ecb.update(ciphertext) + ecb.finalize()
    padded = bytes(a ^ b for a, b in zip(decrypted, keys[64:] + ciphertext, strict=False))
    pad = padded[-1]
    if not 1 <= pad <= 16 or not padded.endswith(bytes([pad]) * pad):
        raise Refused("bad_padding")
    return index, padded[:-pad]


def test_the_session() -> None:
    signing = SigningKey(bytes.fromhex(SESSION["signing_seed_hex"]))
    assert bytes(signing.verify_key) == _unb64(SESSION["session_id"])


@pytest.mark.parametrize("m", DATA["messages"], ids=lambda m: m["id"])
def test_message_keys_open_their_message(m: dict) -> None:
    key = _hmac(bytes(32), bytes.fromhex(m["ratchet_hex"]))
    assert _unb64url(m["message_key"]) == key
    assert m["expanded_hex"] == _expand(key).hex()
    opened = _open(key, _unb64(SESSION["session_id"]), _unb64(m["ciphertext"]))
    assert opened == (m["index"], m["plaintext"].encode())
    assert json.loads(m["plaintext"])["room_id"] == SESSION["room_id"]


def test_a_key_opens_no_other_message() -> None:
    for one, other in itertools.permutations(DATA["messages"], 2):
        with pytest.raises(Refused, match="bad_mac"):
            _open(_unb64url(one["message_key"]), _unb64(SESSION["session_id"]), _unb64(other["ciphertext"]))


# ---------------------------------------------------------------------------
# What the server says of a reported event


def _values(value: object) -> Iterator[object]:
    """The value and everything inside it, keys too."""
    yield value
    if isinstance(value, dict):
        value = [*value, *value.values()]
    for v in value if isinstance(value, list) else []:
        yield from _values(v)


def _read(plaintext: bytes) -> dict:
    """As the app: bad bytes as U+FFFD, and only what every JSON reader takes."""
    try:
        event = json.loads(plaintext.decode("utf-8", "replace"))
    except ValueError:
        raise Refused("plaintext_not_json") from None
    for v in _values(event):
        if isinstance(v, float) and not math.isfinite(v):
            raise Refused("plaintext_not_json")
        if isinstance(v, str) and any("\ud800" <= c <= "\udfff" for c in v):
            raise Refused("plaintext_not_json")
    return event


def check(event: dict, key: bytes, room_id: str) -> dict:
    content = event["content"]
    assert event["type"] == "m.room.encrypted" and event["room_id"] == room_id
    if content["algorithm"] != "m.megolm.v1.aes-sha2":
        raise Refused("not_megolm")
    public_key = _unb64(content["session_id"])
    if len(public_key) != 32 or content["session_id"] != _b64(public_key):
        raise Refused("bad_session_id")
    try:
        message = _unb64(content["ciphertext"])
    except ValueError:
        raise Refused("not_base64") from None
    _, plaintext = _open(key, public_key, message)
    decrypted = _read(plaintext)
    if "type" not in decrypted:
        raise Refused("plaintext_not_event")
    if decrypted["room_id"] != room_id:
        raise Refused("other_room")
    shown = dict(decrypted["content"])
    if "m.relates_to" in content:
        shown.setdefault("m.relates_to", content["m.relates_to"])
    return {"status": "verified", "event_type": decrypted["type"], "content": shown}


@pytest.mark.parametrize("c", DATA["checks"], ids=lambda c: c["id"])
def test_what_the_server_says_of_each_event(c: dict) -> None:
    try:
        result = check(c["event"], _unb64url(c["message_key"]), SESSION["room_id"])
    except Refused as e:
        result = {"status": "failed", "failure": str(e)}
    assert result == c["result"]


def test_messages_the_app_opens_however_they_are_written() -> None:
    written = []
    for c in DATA["checks"]:
        if c["result"]["status"] == "verified":
            message = _unb64(c["event"]["content"]["ciphertext"])
            if _read_message(message)[2] != message[:-72]:
                written.append(c["id"])
    assert written == [
        "fields-in-another-order",
        "fields-twice-the-last-counts",
        "fields-of-other-numbers",
        "numbers-in-more-bytes",
        "index-past-32-bits",
        "index-0-left-out",
    ]


def test_every_failure_is_described_in_the_contract() -> None:
    described = _schema("public-governance", "EvidenceResult")["properties"]["failure"]["description"]
    for c in DATA["checks"]:
        failure = c["result"].get("failure")
        if failure is not None and not failure.startswith("message_"):
            assert re.search(rf"\b{failure}\b", described), failure


def test_the_contracts_pattern_takes_the_keys_and_refuses_the_others() -> None:
    pattern = re.compile(_schema("client-governance", "MegolmMessageKey")["pattern"].strip("^$"))
    keys = {entry["message_key"] for entry in [*DATA["messages"], *DATA["checks"]]}
    assert len(keys) > 10
    for key in keys:
        assert pattern.fullmatch(key) and len(_unb64url(key)) == 32, key
    for refused in DATA["refused_keys"]:
        assert pattern.fullmatch(refused["message_key"]) is None, refused["id"]


def test_ids_are_unique() -> None:
    for section in ("messages", "checks", "refused_keys"):
        ids = [entry["id"] for entry in DATA[section]]
        assert len(ids) == len(set(ids)), section
    events = [c["event"]["event_id"] for c in DATA["checks"]]
    assert len(events) == len(set(events))


# ---- report/attachments.json ----------------------------------------------------------

ATTACHMENTS = json.loads((VECTORS / CHECKED_FILES[1]).read_text(encoding="utf-8"))["messages"]
PARAMETERS = yaml.safe_load((ROOT / SCHEMAS.format("admin-governance")).read_text(encoding="utf-8"))[
    "components"
]["parameters"]


def _takes(parameter: str, value: str) -> bool:
    """Whether viewMedia takes the value in its path."""
    schema = PARAMETERS[parameter]["schema"]
    return len(value) <= 255 and re.fullmatch(schema["pattern"].strip("^$"), value) is not None


def file_at(address: object) -> dict | None:
    parts = address.split("/") if isinstance(address, str) else []
    if len(parts) != 4 or parts[:2] != ["mxc:", ""]:
        return None
    server_name, media_id = parts[2:]
    if not _takes("MediaServerName", server_name) or not _takes("MediaId", media_id):
        return None
    return {"server_name": server_name, "media_id": media_id}


def files_of(content: dict) -> list[dict]:
    def part(message: dict, name: str) -> dict:
        return message[name] if isinstance(message.get(name), dict) else {}

    found: list[dict] = []
    for message in (content, part(content, "m.new_content")):
        info = part(message, "info")
        for named in (
            *(message.get(name) for name in ("file", "url", "avatar_url")),
            *(info.get(name) for name in ("thumbnail_file", "thumbnail_url")),
        ):
            file = file_at(named.get("url") if isinstance(named, dict) else named)
            if file is not None and file not in found:
                found.append(file)
    return found


def test_the_files_that_messages_name() -> None:
    ids = [case["id"] for case in ATTACHMENTS]
    assert len(ids) == len(set(ids))
    for case in ATTACHMENTS:
        assert files_of(case["content"]) == case["files"], case["id"]
